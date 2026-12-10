//! Opening a web address in the person's browser. A check (`nr_launch`) opens nothing: it says
//! on stderr which address would have opened, as `address<TAB>…`, for the check to read.

use crate::nr::nr_launch;
use gpui::App;

/// Opens `address` in the browser.
pub fn open_address(address: &str, cx: &mut App) {
    if nr_launch().unattended {
        eprintln!("address\t{address}");
    } else {
        cx.open_url(address);
    }
}
