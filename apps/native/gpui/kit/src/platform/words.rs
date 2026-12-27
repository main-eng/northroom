//! What the system does with selected words: look them up, translate them, share them, each in a
//! panel of its own. A Mac does all three, and Windows shares. Linux has no such panels, and
//! offers none. A check (`nr_launch`) opens no panel: it says on stderr what would have been
//! sent, as `look-up<TAB>…`, for the check to read. To translate it does load the library that
//! opens the panel, and says whether it did: only a build a team signed carries it, so only a check
//! of that build can tell.

use crate::nr::nr_launch;
use gpui::{Pixels, Point, Window};
use northroom_core::menus::text::{Send, Sends};

/// What this computer's system does with selected words.
pub fn system_sends() -> Sends {
    #[cfg(target_os = "macos")]
    return super::mac::sends();
    #[cfg(target_os = "windows")]
    return Sends {
        shares: true,
        ..Sends::default()
    };
    #[cfg(target_os = "linux")]
    Sends::default()
}

/// Has the system do `send` with `words`, in a panel at window point `at`.
pub fn send_words(send: Send, words: &str, at: Point<Pixels>, window: &Window) {
    if nr_launch().unattended {
        eprintln!("{}\t{}", send.id(), words.escape_debug());
        #[cfg(target_os = "macos")]
        if send == Send::Translate {
            eprintln!("translate-library\t{}", super::mac::can_translate());
        }
        return;
    }
    #[cfg(target_os = "macos")]
    super::mac::send(send, words, window, at);
    #[cfg(target_os = "windows")]
    if send == Send::Share {
        super::windows::share_words(words, window);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (at, window);
}

/// The words selected in the web page that has the keys, where one is hosted as a view of the
/// system's (`hosted`), which only a Mac does.
pub fn selected_in_a_web_page(window: &Window) -> Option<String> {
    #[cfg(target_os = "macos")]
    return super::mac::hosted_words(window);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}
