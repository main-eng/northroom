//! Opening a web address: a link pressed anywhere in the app opens in a web tab, or with ⌥ in
//! the person's browser (`follow_address`, ADR-0028). A check (`nr_launch`) opens nothing in
//! the browser: it says on stderr which address would have opened, as `address<TAB>…`, for the
//! check to read.

use crate::nr::nr_launch;
use gpui::App;
use northroom_core::web::Follow;

/// Follows a link to `address`, pressed with ⌥ (`elsewhere`) or not, where the core says
/// (`web::follow`): in a web tab beside the one in use, which the core opens, or in the
/// system's browser or mail app. True when a tab opened, so the window catches up.
pub fn follow_address(address: &str, elsewhere: bool, cx: &mut App) -> bool {
    match northroom_core::web::ffi::web_follow(address, elsewhere) {
        Follow::Tab => true,
        Follow::System => {
            open_address(address, cx);
            false
        }
        Follow::Nothing => false,
    }
}

/// Opens `address` in the browser, or in the app its kind belongs to. Where Northroom is itself
/// the default browser the system would hand it straight back, so it goes to another
/// (`open_in_another_browser`).
pub fn open_address(address: &str, cx: &mut App) {
    if nr_launch().unattended {
        eprintln!("address\t{address}");
        return;
    }
    #[cfg(target_os = "macos")]
    if super::mac::open_in_another_browser(address) {
        return;
    }
    cx.open_url(address);
}
