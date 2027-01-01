//! Opening a web address: a link pressed anywhere in the app opens in the person's default
//! browser, which is a web tab when that is Northroom, or with ⌥ in the other of the two
//! (`follow_address`, ADR-0028). A check (`nr_launch`) opens nothing in the browser: it says on
//! stderr which address would have opened, as `address<TAB>…`, for the check to read.

use crate::nr::nr_launch;
use gpui::App;
use northroom_core::web::Follow;

/// Follows a link to `address`, pressed with ⌥ (`elsewhere`) or not, where the core says
/// (`web::follow`): in a web tab beside the one in use, which the core opens, or in the
/// system's browser or mail app. The system is asked at each press which browser is the default,
/// so a change of it holds from the next one. True when a tab opened, so the window catches up.
pub fn follow_address(address: &str, elsewhere: bool, cx: &mut App) -> bool {
    #[cfg(target_os = "macos")]
    let default = super::mac::is_default_browser(address);
    // No web tabs there, so it is never Northroom.
    #[cfg(not(target_os = "macos"))]
    let default = false;
    match northroom_core::web::ffi::web_follow(address, default, elsewhere) {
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
