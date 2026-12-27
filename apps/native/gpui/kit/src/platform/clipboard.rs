//! The clipboard behind every copy and paste in the app, text and files alike. Normally it is
//! the system clipboard (GPUI's, plus the platform's for files). In a check (an unattended run,
//! `nr_launch`) it is private to the check: a named pasteboard on macOS, in-process elsewhere.

use crate::nr::nr_launch;
use gpui::{App, ClipboardItem, Image, ImageFormat};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// A copy the person asked for whose text takes a while to read: it goes on the clipboard unless
/// something was copied, or asked to be, after it.
pub struct ClaimedClipboard {
    asked: u64,
    held: u64,
    /// The copy is caught, not kept (`catch_copy`).
    heard: Option<Heard>,
}

impl ClaimedClipboard {
    /// The person asks for a copy now.
    pub fn now(cx: &App) -> Self {
        let heard = CATCHING.take();
        // One that is caught is no copy, and an earlier one still being read stands.
        let asked = match heard {
            Some(_) => ASKED.load(Ordering::Relaxed),
            None => ASKED.fetch_add(1, Ordering::Relaxed) + 1,
        };
        Self {
            asked,
            held: other_copies(cx),
            heard,
        }
    }

    /// Puts `text` on the clipboard, unless what is there or on its way was asked for later.
    pub fn write(self, text: &str, cx: &mut App) {
        if self.stands(cx) {
            write_clipboard(text, cx);
        } else if let Some(heard) = self.heard {
            heard(text.to_owned(), cx);
        }
    }

    fn stands(&self, cx: &App) -> bool {
        self.heard.is_none()
            && ASKED.load(Ordering::Relaxed) == self.asked
            && other_copies(cx) == self.held
    }
}

/// Hears the words of a copy that was caught.
type Heard = Box<dyn FnOnce(String, &mut App)>;

thread_local! {
    /// Who hears the next copy in the clipboard's place; copies run on the main thread.
    static CATCHING: Cell<Option<Heard>> = const { Cell::new(None) };
}

/// Has the next words copied go to `heard` and not to the clipboard, until `stop_catching`: any
/// view says what is selected in it by copying it. Files and pictures copied meanwhile go
/// nowhere, as they are no words.
pub fn catch_copy(heard: Heard) {
    CATCHING.set(Some(heard));
}

/// Copies go to the clipboard again. True when no words were copied, nor are being read.
pub fn stop_catching() -> bool {
    CATCHING.take().is_some()
}

/// Whether the next copy is to be caught (`catch_copy`).
pub fn is_catching() -> bool {
    let catching = CATCHING.take();
    let is = catching.is_some();
    CATCHING.set(catching);
    is
}

/// Whether a picture copied here can be pasted in other programs. GPUI offers them words alone on
/// Linux, X11 and Wayland.
pub const COPIES_PICTURES: bool = cfg!(not(target_os = "linux"));

/// Copies the picture file at `path` as a picture once it is read, off the window's thread,
/// unless something was copied since.
pub fn copy_picture(path: &str, cx: &mut App) {
    if is_catching() {
        return;
    }
    let copy = ClaimedClipboard::now(cx);
    let path = path.to_owned();
    let read = cx.background_executor().spawn(async move {
        let png = super::picture::png_of(&path);
        if png.is_none() {
            eprintln!("clipboard\t{path} could not be read as a picture to copy");
        }
        png
    });
    cx.spawn(async move |cx| {
        let Some(png) = read.await else { return };
        cx.update(|cx| {
            if copy.stands(cx) {
                write_picture(png, cx);
            }
        });
    })
    .detach();
}

fn write_picture(png: Vec<u8>, cx: &mut App) {
    ASKED.fetch_add(1, Ordering::Relaxed);
    if nr_launch().unattended {
        check::write_picture(&png);
    } else {
        let picture = Image::from_bytes(ImageFormat::Png, png);
        cx.write_to_clipboard(ClipboardItem::new_image(&picture));
    }
}

/// How often this app was asked to copy something.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// A number that changes as any program copies: the system's count of them, or on Linux, which
/// keeps none, one made of what was copied.
fn other_copies(cx: &App) -> u64 {
    if nr_launch().unattended {
        return 0;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        super::mac::pasteboard::general_change_count().unsigned_abs() as u64
    }
    #[cfg(target_os = "windows")]
    {
        let _ = cx;
        // SAFETY: takes nothing and reads a number.
        let count = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        u64::from(count)
    }
    #[cfg(target_os = "linux")]
    {
        of_what_is_held(cx.read_from_clipboard().as_ref())
    }
}

/// A number made of what the clipboard holds: its words and its pictures.
#[cfg(any(test, target_os = "linux"))]
fn of_what_is_held(item: Option<&ClipboardItem>) -> u64 {
    use gpui::ClipboardEntry;
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut held = DefaultHasher::new();
    for entry in item.into_iter().flat_map(ClipboardItem::entries) {
        match entry {
            ClipboardEntry::String(words) => (0, words.text()).hash(&mut held),
            ClipboardEntry::Image(picture) => (1, &picture.bytes).hash(&mut held),
            ClipboardEntry::ExternalPaths(files) => (2, files.paths()).hash(&mut held),
        }
    }
    held.finish()
}

pub fn write_clipboard(text: &str, cx: &mut App) {
    if let Some(heard) = CATCHING.take() {
        return heard(text.to_owned(), cx);
    }
    ASKED.fetch_add(1, Ordering::Relaxed);
    if nr_launch().unattended {
        check::write(text);
    } else {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }
}

/// The clipboard text, if any.
pub fn read_clipboard(cx: &App) -> Option<String> {
    if nr_launch().unattended {
        check::read()
    } else {
        cx.read_from_clipboard().and_then(|item| item.text())
    }
}

/// Puts `paths` on the clipboard as files, plus the paths as text (one per line) for terminals
/// and text fields.
#[cfg(not(target_os = "linux"))]
pub fn write_clipboard_files(paths: &[PathBuf], _: &mut App) {
    if is_catching() {
        return;
    }
    ASKED.fetch_add(1, Ordering::Relaxed);
    if nr_launch().unattended {
        check::write_files(paths);
    } else {
        super::write_files(paths);
    }
}

/// Puts `paths` on the clipboard as text, one per line. GPUI's Linux clipboard (X11 and Wayland)
/// is text only, so file managers can't paste them but terminals and fields can. The app
/// remembers what it wrote (`Copied`) so its own folders can paste the files.
#[cfg(target_os = "linux")]
pub fn write_clipboard_files(paths: &[PathBuf], cx: &mut App) {
    if is_catching() {
        return;
    }
    ASKED.fetch_add(1, Ordering::Relaxed);
    if nr_launch().unattended {
        check::write_files(paths);
        return;
    }
    let copied = Copied::of(paths);
    cx.write_to_clipboard(ClipboardItem::new_string(copied.words.clone()));
    COPIED.with(|kept| *kept.borrow_mut() = Some(copied));
}

/// The picture the clipboard holds when it holds one and no words (a screenshot copied, not
/// a page's words with their pictures): what it is made of, and the ending a file of its
/// kind has.
pub fn clipboard_picture(cx: &App) -> Option<(Vec<u8>, &'static str)> {
    use gpui::ClipboardEntry;
    if nr_launch().unattended {
        return check::read_picture().map(|png| (png, "png"));
    }
    let item = cx.read_from_clipboard()?;
    if item.text().is_some_and(|words| !words.is_empty()) {
        return None;
    }
    item.into_entries().find_map(|entry| match entry {
        ClipboardEntry::Image(picture) => Some((picture.bytes, picture.format.extension())),
        _ => None,
    })
}

/// The files on the clipboard, in order; none when it holds no files.
#[cfg(not(target_os = "linux"))]
pub fn read_clipboard_files(cx: &App) -> Vec<PathBuf> {
    use gpui::ClipboardEntry;
    if nr_launch().unattended {
        return check::read_files();
    }
    let Some(item) = cx.read_from_clipboard() else {
        return Vec::new();
    };
    item.into_entries()
        .find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
            ClipboardEntry::String(_) | ClipboardEntry::Image(_) => None,
        })
        .unwrap_or_default()
}

/// The files the app copied, as long as the clipboard still holds the exact text written for
/// them (`Copied::files_while`). GPUI's Linux clipboard never returns files, and text copied
/// elsewhere is never treated as files.
#[cfg(target_os = "linux")]
pub fn read_clipboard_files(cx: &App) -> Vec<PathBuf> {
    if nr_launch().unattended {
        return check::read_files();
    }
    let words = cx.read_from_clipboard().and_then(|item| item.text());
    COPIED.with(|kept| {
        kept.borrow()
            .as_ref()
            .map_or_else(Vec::new, |copied| copied.files_while(words.as_deref()))
    })
}

#[cfg(target_os = "linux")]
thread_local! {
    /// The files the app last copied; copy and paste run on the main thread.
    static COPIED: std::cell::RefCell<Option<Copied>> = const { std::cell::RefCell::new(None) };
}

/// Files copied to a text-only clipboard: the text written (one path per line) and the paths.
#[cfg(any(test, target_os = "linux"))]
#[derive(Clone, Debug, PartialEq)]
struct Copied {
    words: String,
    paths: Vec<PathBuf>,
}

#[cfg(any(test, target_os = "linux"))]
impl Copied {
    fn of(paths: &[PathBuf]) -> Self {
        let lines: Vec<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        Self {
            words: lines.join("\n"),
            paths: paths.to_vec(),
        }
    }

    /// The files while the clipboard text matches exactly; none once anything else is copied.
    fn files_while(&self, words: Option<&str>) -> Vec<PathBuf> {
        if words == Some(self.words.as_str()) {
            self.paths.clone()
        } else {
            Vec::new()
        }
    }
}

/// Whether the clipboard holds files, which enables a folder's Paste.
#[cfg(target_os = "macos")]
pub fn clipboard_holds_files(_: &App) -> bool {
    has_files()
}

/// Whether the clipboard holds files, which enables a folder's Paste.
#[cfg(not(target_os = "macos"))]
pub fn clipboard_holds_files(cx: &App) -> bool {
    !read_clipboard_files(cx).is_empty()
}

/// Whether the clipboard holds anything to paste, which enables a text's Paste.
#[cfg(target_os = "macos")]
pub fn clipboard_holds_paste(_: &App) -> bool {
    holds_paste()
}

/// Whether the clipboard holds anything to paste, which enables a text's Paste.
#[cfg(not(target_os = "macos"))]
pub fn clipboard_holds_paste(cx: &App) -> bool {
    if nr_launch().unattended {
        return check::read().is_some()
            || !check::read_files().is_empty()
            || check::read_picture().is_some();
    }
    let held = cx.read_from_clipboard();
    held.is_some_and(|item| !item.entries().is_empty())
}

/// Whether the clipboard holds text, files or a picture, which enables the menu bar's Paste
/// (fields paste text, folders files, and a message box takes all three). Reads only the types
/// on the system clipboard: reading what is on it can ask the person first.
#[cfg(target_os = "macos")]
pub(crate) fn holds_paste() -> bool {
    if nr_launch().unattended {
        check::read().is_some() || check::has_files() || check::read_picture().is_some()
    } else {
        use super::mac::pasteboard::{general_has_picture, general_has_words};
        general_has_words() || has_files() || general_has_picture()
    }
}

/// Whether the clipboard holds files. Reads only the types on the system clipboard.
#[cfg(target_os = "macos")]
fn has_files() -> bool {
    if nr_launch().unattended {
        check::has_files()
    } else {
        super::mac::pasteboard::general_has_files()
    }
}

#[cfg(target_os = "macos")]
mod check {
    pub use super::super::mac::pasteboard::{
        check_has_files as has_files, check_read as read, check_read_files as read_files,
        check_read_picture as read_picture, check_write as write, check_write_files as write_files,
        check_write_picture as write_picture,
    };
}

#[cfg(not(target_os = "macos"))]
mod check {
    use std::cell::RefCell;
    use std::path::PathBuf;

    /// The check's clipboard contents: text, files with their paths as text, or a picture.
    #[derive(Default)]
    struct Kept {
        words: Option<String>,
        files: Vec<PathBuf>,
        picture: Option<Vec<u8>>,
    }

    thread_local! {
        /// The check's clipboard; copy and paste run on the main thread.
        static KEPT: RefCell<Kept> = RefCell::new(Kept::default());
    }

    pub fn write(text: &str) {
        KEPT.with(|kept| {
            *kept.borrow_mut() = Kept {
                words: Some(text.to_owned()),
                ..Kept::default()
            }
        });
    }

    pub fn read() -> Option<String> {
        KEPT.with(|kept| kept.borrow().words.clone())
    }

    pub fn write_files(paths: &[PathBuf]) {
        let lines: Vec<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        KEPT.with(|kept| {
            *kept.borrow_mut() = Kept {
                words: Some(lines.join("\n")),
                files: paths.to_vec(),
                picture: None,
            }
        });
    }

    pub fn write_picture(png: &[u8]) {
        KEPT.with(|kept| {
            *kept.borrow_mut() = Kept {
                picture: Some(png.to_vec()),
                ..Kept::default()
            }
        });
    }

    pub fn read_picture() -> Option<Vec<u8>> {
        KEPT.with(|kept| kept.borrow().picture.clone())
    }

    pub fn read_files() -> Vec<PathBuf> {
        KEPT.with(|kept| kept.borrow().files.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{Copied, check, of_what_is_held};
    use gpui::{ClipboardItem, Image, ImageFormat};

    /// A slow copy stays off a clipboard that took something else meanwhile, a screenshot too.
    #[test]
    fn a_picture_copied_changes_what_is_held_as_words_do() {
        let picture = |bytes: &[u8]| {
            let picture = Image::from_bytes(ImageFormat::Png, bytes.to_vec());
            Some(ClipboardItem::new_image(&picture))
        };
        let words = |words: &str| Some(ClipboardItem::new_string(words.to_owned()));
        let held = [None, words("a"), words("b"), picture(b"a"), picture(b"b")];
        let numbers = held.each_ref().map(|item| of_what_is_held(item.as_ref()));
        let apart: std::collections::BTreeSet<u64> = numbers.into_iter().collect();
        assert_eq!(apart.len(), held.len(), "{numbers:?}");
        assert_eq!(
            numbers,
            held.each_ref().map(|item| of_what_is_held(item.as_ref()))
        );
    }

    /// On a text-only clipboard (Linux), copied files paste only while the clipboard holds the
    /// exact text written for them. The same paths copied elsewhere, a later copy, or an empty
    /// clipboard give no files.
    #[test]
    fn copied_files_are_pasted_only_while_their_words_are_on_the_clipboard() {
        let paths = vec![
            std::path::PathBuf::from("/drive/a picture ✓.png"),
            std::path::PathBuf::from("/drive/Notes"),
        ];
        let copied = Copied::of(&paths);
        assert_eq!(copied.words, "/drive/a picture ✓.png\n/drive/Notes");
        assert_eq!(copied.files_while(Some(&copied.words)), paths);
        assert!(copied.files_while(Some("/drive/Notes")).is_empty());
        assert!(
            copied
                .files_while(Some("/drive/a picture ✓.png\n/drive/Notes\n"))
                .is_empty()
        );
        assert!(copied.files_while(None).is_empty());
    }

    /// The check's pasteboard is shared by the process, so these tests take turns.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A check's copy lands on its own clipboard and reads back, and the general pasteboard's
    /// change count doesn't move.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_check_never_touches_the_persons_pasteboard() {
        let _turn = TURN.lock().expect("no test panicked holding the turn");
        use crate::platform::mac::pasteboard::{check_change_count, general_change_count};
        let (general, own) = (general_change_count(), check_change_count());
        let copied = "a check's copy ✓\nsecond line";
        check::write(copied);
        assert_eq!(check::read().as_deref(), Some(copied));
        assert!(
            check_change_count() > own,
            "the copy reached the check's own pasteboard"
        );
        assert_eq!(
            general_change_count(),
            general,
            "the person's pasteboard was not written"
        );
    }

    /// A check's file copy lands on its own clipboard as files plus paths, one per line, and the
    /// general pasteboard is never written.
    #[test]
    fn a_checks_copied_files_are_read_back_as_files_and_paths() {
        let _turn = TURN.lock().expect("no test panicked holding the turn");
        #[cfg(target_os = "macos")]
        use crate::platform::mac::pasteboard::general_change_count;
        #[cfg(target_os = "macos")]
        let general = general_change_count();
        let folder = std::env::temp_dir().join("northroom clipboard ✓");
        let paths = vec![folder.join("a picture.png"), folder.join("Notes")];
        check::write_files(&paths);
        assert_eq!(check::read_files(), paths);
        assert_eq!(
            check::read().as_deref(),
            Some(format!("{}\n{}", paths[0].display(), paths[1].display()).as_str())
        );
        #[cfg(target_os = "macos")]
        {
            assert!(check::has_files());
            assert_eq!(general_change_count(), general);
        }
        check::write("words only");
        assert!(check::read_files().is_empty());
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn a_check_keeps_its_copies_in_the_process() {
        let _turn = TURN.lock().expect("no test panicked holding the turn");
        let copied = "a check's copy ✓\nsecond line";
        check::write(copied);
        assert_eq!(check::read().as_deref(), Some(copied));
    }

    /// Of two slow copies the one asked for last is pasted, whichever is read first, and neither
    /// is put over one made since.
    #[gpui::test]
    fn the_copy_asked_for_last_is_the_one_kept(cx: &mut gpui::TestAppContext) {
        use super::{ClaimedClipboard, read_clipboard, write_clipboard};
        let _turn = TURN.lock().expect("no test panicked holding the turn");
        let pasted = cx.update(|cx| {
            let first = ClaimedClipboard::now(cx);
            let second = ClaimedClipboard::now(cx);
            first.write("first", cx);
            second.write("second", cx);
            let pasted = read_clipboard(cx);
            let slow = ClaimedClipboard::now(cx);
            write_clipboard("since", cx);
            slow.write("slow", cx);
            (pasted, read_clipboard(cx))
        });
        let words = |words: &str| Some(words.to_owned());
        assert_eq!(pasted, (words("second"), words("since")));
    }

    /// What is selected is heard by copying it, at once or once it is read, and the person's
    /// clipboard keeps what they put there. Files are no words.
    #[gpui::test]
    fn a_caught_copy_is_heard_and_leaves_the_clipboard_alone(cx: &mut gpui::TestAppContext) {
        use super::{ClaimedClipboard, catch_copy, read_clipboard, stop_catching};
        use super::{write_clipboard, write_clipboard_files};
        use std::{cell::RefCell, rc::Rc};
        let _turn = TURN.lock().expect("no test panicked holding the turn");
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hears = || {
            let heard = heard.clone();
            catch_copy(Box::new(move |words, _| heard.borrow_mut().push(words)));
        };
        cx.update(|cx| {
            write_clipboard("theirs", cx);
            hears();
            write_clipboard("at once", cx);
            assert!(!stop_catching(), "it was heard");
            hears();
            let slow = ClaimedClipboard::now(cx);
            assert!(!stop_catching(), "it is being read");
            slow.write("once read", cx);
            hears();
            write_clipboard_files(&[std::path::PathBuf::from("/drive/Notes")], cx);
            assert!(stop_catching(), "no words were copied");
            assert_eq!(read_clipboard(cx).as_deref(), Some("theirs"));
            // One the person asked for before, which is still being read, is copied all the same.
            let copy = ClaimedClipboard::now(cx);
            hears();
            ClaimedClipboard::now(cx).write("looked up", cx);
            copy.write("copied", cx);
            assert_eq!(read_clipboard(cx).as_deref(), Some("copied"));
        });
        assert_eq!(*heard.borrow(), ["at once", "once read", "looked up"]);
    }

    /// Linux counts no copies: one made in another program is known by its words.
    #[gpui::test]
    #[cfg(target_os = "linux")]
    fn a_copy_made_in_another_program_is_not_written_over(cx: &mut gpui::TestAppContext) {
        use super::{ClaimedClipboard, read_clipboard, write_clipboard};
        let _turn = TURN.lock().expect("no test panicked holding the turn");
        cx.update(|cx| {
            write_clipboard("before", cx);
            let slow = ClaimedClipboard::now(cx);
            let theirs = gpui::ClipboardItem::new_string("another program's".to_owned());
            cx.write_to_clipboard(theirs);
            slow.write("slow", cx);
            assert_eq!(read_clipboard(cx).as_deref(), Some("another program's"));
        });
    }
}
