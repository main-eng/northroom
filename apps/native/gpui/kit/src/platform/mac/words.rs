//! What the system does with selected words, each in a panel of its own beside them: Look Up, the
//! translation popover and the share sheet.
//!
//! Apple gives its translation popover to Swift alone, so a small library beside the app opens it
//! (`gpui/shell/translate`, `scripts/bundle.sh`). It is loaded the first time words are translated,
//! as it brings SwiftUI with it. A build that carries none doesn't offer Translate.

use super::appkit::{Id, Point, ns_string, view_of};
use super::files::share_items;
use gpui::{Bounds, Pixels, Window, size};
use northroom_core::menus::text::{Send, Sends};
use objc2::{class, msg_send, sel};
use std::ffi::{CStr, c_char, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Plain text by its name from before uniform types (`NSStringPboardType`): asked for the name it
/// has now, WebKit says it wrote the words and writes none.
const WORDS: &str = "NSStringPboardType";

/// What this Mac does with selected words.
pub fn sends() -> Sends {
    Sends {
        looks_up: true,
        translates: translator().is_some(),
        shares: true,
    }
}

/// Does `send` with `words`, in a panel at window point `at`.
pub fn send(send: Send, words: &str, window: &Window, at: gpui::Point<Pixels>) {
    let place = Bounds::new(at, size(Pixels::ZERO, Pixels::ZERO));
    let view = view_of(window);
    // GPUI's view isn't flipped; its origin is at the bottom left.
    let there = crate::zoom::system(place, crate::zoom::backing_scale(window));
    let point = Point {
        x: there.x,
        y: crate::zoom::system_height(window) - there.y,
    };
    match send {
        Send::LookUp => look_up(words, view, point),
        Send::Translate => translate(words, view, point),
        Send::Share => {
            // SAFETY: an autoreleased array of an autoreleased string.
            let items = unsafe { msg_send![class!(NSArray), arrayWithObject: ns_string(words)] };
            share_items(items, window, place);
        }
    }
}

fn look_up(words: &str, view: Id, at: Point) {
    // SAFETY: a live view of the app's, on the main thread; the attributed string is released
    // once the view has taken it.
    unsafe {
        let said: Id = msg_send![class!(NSAttributedString), alloc];
        let said: Id = msg_send![said, initWithString: ns_string(words)];
        let _: () = msg_send![view, showDefinitionForAttributedString: said, atPoint: at];
        let _: () = msg_send![said, release];
    }
}

/// The library that opens the translation popover, where the app carries it and the system is new
/// enough to have one (macOS 14.4).
fn translator() -> Option<PathBuf> {
    let (major, minor, _) = super::system_version();
    let program = std::env::current_exe().ok()?;
    let library = program
        .parent()?
        .parent()?
        .join("Frameworks/NorthroomTranslate.dylib");
    ((major, minor) >= (14, 4) && library.exists()).then_some(library)
}

/// `nr_translate` in `gpui/shell/translate/NorthroomTranslate.swift`: the view, the words as
/// NUL-terminated UTF-8, and the point in the view the popover hangs from.
type Translate = unsafe extern "C" fn(*mut c_void, *const c_char, f64, f64);

/// The library's one call, loaded once.
fn opener() -> Option<Translate> {
    static OPENER: OnceLock<Option<Translate>> = OnceLock::new();
    *OPENER.get_or_init(|| {
        let library = crate::core::c(&translator()?.to_string_lossy());
        // SAFETY: a library of the app's own, signed with it and never unloaded, whose
        // `nr_translate` is declared as `Translate`.
        unsafe {
            let loaded = libc::dlopen(library.as_ptr(), libc::RTLD_NOW);
            let found = if loaded.is_null() {
                std::ptr::null_mut()
            } else {
                libc::dlsym(loaded, c"nr_translate".as_ptr())
            };
            if found.is_null() {
                let why = CStr::from_ptr(libc::dlerror()).to_string_lossy();
                eprintln!("words\tthe translation library did not load: {why}");
                return None;
            }
            Some(std::mem::transmute::<*mut c_void, Translate>(found))
        }
    })
}

/// Whether the translation library loads, which it then is.
pub fn can_translate() -> bool {
    opener().is_some()
}

fn translate(words: &str, view: Id, at: Point) {
    let Some(open) = opener() else { return };
    let words = crate::core::c(words);
    // SAFETY: a live view of the app's and a NUL-terminated string, on the main thread. The
    // library keeps what it shows until the popover closes, and copies the words.
    unsafe { open(view.cast(), words.as_ptr(), at.x, at.y) };
}

/// The words selected in the web page that has the keys in `window`, which GPUI's views know
/// nothing of: a live page or a web tab. `None` when a view of GPUI's has them, or nothing is
/// selected.
pub fn hosted_words(window: &Window) -> Option<String> {
    let view = view_of(window);
    // SAFETY: live objects of the app's on the main thread. A responder that answers
    // `writeSelectionToPasteboard:types:` is asked as the Services menu asks it
    // (`NSServicesMenuRequestor`), with a pasteboard made for this and let go of after.
    unsafe {
        let held: Id = msg_send![view, window];
        let asked: Id = msg_send![held, firstResponder];
        if asked.is_null() || asked == view {
            return None;
        }
        let writes = sel!(writeSelectionToPasteboard:types:);
        let answers: bool = msg_send![asked, respondsToSelector: writes];
        if !answers {
            return None;
        }
        let pasteboard: Id = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
        let types: Id = msg_send![class!(NSArray), arrayWithObject: ns_string(WORDS)];
        let wrote: bool = msg_send![asked, writeSelectionToPasteboard: pasteboard, types: types];
        let words = wrote
            .then(|| super::pasteboard::words_on(pasteboard))
            .flatten();
        let _: () = msg_send![pasteboard, releaseGlobally];
        words.filter(|words| !words.is_empty())
    }
}
