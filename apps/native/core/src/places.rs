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
use std::collections::hash_map::{Entry, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The drives that are open and not shown, by their computers' keys; this computer's own has
/// none.
#[derive(Default)]
pub(crate) struct Aside(HashMap<Option<String>, Columns>);

impl Aside {
    /// Puts the drive of the computer with `key`, or this one's, in the `window`, and the one
    /// there aside. One not here yet is what `open` finds. False when that is none: the window
    /// then shows what it did.
    fn show(
        &mut self,
        key: Option<&str>,
        window: &Mutex<Option<Columns>>,
        open: impl FnOnce(&str) -> Option<Columns>,
    ) -> bool {
        let next = self.0.remove(&key.map(str::to_owned));
        let Some(mut next) = next.or_else(|| open(key?)) else {
            return false;
        };
        let mut window = window.relock();
        if let Some(mut before) = window.take() {
            before.keep_tabs();
            next.sits_as(&before);
            self.0.insert(before.computer().map(str::to_owned), before);
        }
        *window = Some(next);
        true
    }

    /// The drive of the computer with `key`, which is not the one shown. One not here yet is what
    /// `open` finds.
    fn opened(
        &mut self,
        key: &str,
        open: impl FnOnce(&str) -> Option<Columns>,
    ) -> Option<&mut Columns> {
        match self.0.entry(Some(key.to_owned())) {
            Entry::Occupied(there) => Some(there.into_mut()),
            Entry::Vacant(place) => open(key).map(|drive| place.insert(drive)),
        }
    }
}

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
        if !aside.show(key, &app.columns, crate::ffi::open_drive_there) {
            return false;
        }
    }
    crate::ffi::another_drive_shows();
    true
}

/// Shows the session `id` in the window, and first the drive of the computer it runs on.
pub(crate) fn go_to(id: &str) {
    if show_drive_of(id) {
        with_columns(|columns| columns.show_session(id));
    }
    crate::ffi::watch_open_columns();
}

/// As `go_to`, in a tab of its own.
pub(crate) fn go_to_in_tab(id: &str) {
    if show_drive_of(id) {
        with_columns(|columns| columns.show_in_tab(id));
    }
    crate::ffi::watch_open_columns();
}

/// Shows the drive of the computer the session `id` runs on, which knows of it from then on:
/// another computer's may never have been opened here. False when that computer has none here.
fn show_drive_of(id: &str) -> bool {
    let Some(far) = Elsewhere::of(id) else {
        return show(None);
    };
    let title = title_of(&far);
    show(Some(&far.computer))
        && with_columns(|columns| columns.list_far_session(&far, &title)).is_some()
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

/// These sessions of the computer with `key` are not there any more: they end here too, with their
/// tabs.
pub(crate) fn ended(key: &str, sessions: &[String]) {
    for session in sessions {
        let far = Elsewhere {
            computer: key.to_owned(),
            session: session.clone(),
        };
        leave(&far, Columns::session_ended_there);
    }
    crate::notify_changed();
}

/// The person ended `far` here, and closed its tabs with it.
pub(crate) fn end(far: &Elsewhere) {
    leave(far, Columns::end_session);
    crate::notify_changed();
}

/// Takes `far` out of the drive it is in by `ends`, and lets go of its terminal here.
fn leave(far: &Elsewhere, ends: fn(&mut Columns, &str)) {
    let id = far.id();
    with_drive(Some(&far.computer), |columns| ends(columns, &id));
    let shown = crate::app().sessions.relock().remove(&id);
    if let Some(shown) = shown {
        shown.leave();
    }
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
/// in a tab of that computer's drive here too, which opens for it when it was not shown yet.
pub(crate) fn opened_there(key: &str, path: &Path) {
    let Some(app) = crate::started() else {
        return;
    };
    let waits = |columns: &mut Columns| columns.open_from_outside(path, Opening::Behind);
    let opened = {
        let mut aside = app.aside.relock();
        if shown().as_deref() == Some(key) {
            with_columns(waits)
        } else {
            let drive = aside.opened(key, crate::ffi::open_drive_there);
            drive.map(waits)
        }
    };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;

    /// A drive with a file in it, of the computer with `key`, or of this one.
    fn drive(key: Option<&str>) -> (tempfile::TempDir, Columns) {
        let kept = tempfile::tempdir().expect("a folder");
        let (root, metadata) = (kept.path().join("Drive"), kept.path().join("Kept"));
        std::fs::create_dir_all(&root).expect("the drive");
        std::fs::create_dir_all(&metadata).expect("what is kept of it");
        std::fs::write(root.join("Notes.md"), "words").expect("a file");
        let workspace = Workspace::open(&root, &metadata).expect("it opens");
        let mut columns = Columns::open(workspace).expect("columns");
        if let Some(key) = key {
            columns.is_of(key);
        }
        (kept, columns)
    }

    /// The computer whose drive is in `window`, and how many tabs it has.
    fn in_window(window: &Mutex<Option<Columns>>) -> Option<(Option<String>, usize)> {
        let window = window.relock();
        let shown = window.as_ref()?;
        Some((shown.computer().map(str::to_owned), shown.tab_count()))
    }

    #[test]
    fn a_computer_with_no_drive_here_leaves_the_window_as_it_was() {
        let (kept, mut own) = drive(None);
        let notes = kept.path().join("Drive").join("Notes.md");
        own.open_from_outside(&notes, Opening::Behind)
            .expect("it opens");
        let window = Mutex::new(Some(own));
        let was = in_window(&window);
        let mut aside = Aside::default();
        assert!(!aside.show(Some("forgotten"), &window, |_| None));
        assert!(was.is_some() && in_window(&window) == was);
        // One that has a drive is shown, and this one's comes back as it was.
        let (_theirs, far) = drive(Some("ab12"));
        assert!(aside.show(Some("ab12"), &window, |_| Some(far)));
        let shown = in_window(&window).expect("a drive");
        assert_eq!(shown.0.as_deref(), Some("ab12"));
        assert!(aside.show(None, &window, |_| None));
        assert_eq!(in_window(&window), was);
    }

    #[test]
    fn what_an_agent_opened_on_a_computer_not_shown_yet_waits_in_its_drive() {
        let (_kept, own) = drive(None);
        let window = Mutex::new(Some(own));
        let (theirs, far) = drive(Some("ab12"));
        let before = far.tab_count();
        let notes = theirs.path().join("Drive").join("Notes.md");
        let mut aside = Aside::default();
        assert!(aside.opened("forgotten", |_| None).is_none());
        let there = aside.opened("ab12", |_| Some(far)).expect("its drive");
        there
            .open_from_outside(&notes, Opening::Behind)
            .expect("it opens");
        assert!(aside.show(Some("ab12"), &window, |_| None), "it is open");
        assert_eq!(in_window(&window), Some((Some("ab12".into()), before + 1)));
    }
}
