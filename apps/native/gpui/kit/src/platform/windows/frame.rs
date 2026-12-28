//! What GPUI leaves out of a window whose title bar is the app's own: moving it, and giving it
//! back the size it had before it filled the screen.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    HTCAPTION, PostMessageW, SC_MOVE, SW_RESTORE, ShowWindowAsync, WM_SYSCOMMAND,
};

/// Has `window` follow the pointer until its button is let go, as when a title bar of the system's
/// is dragged: it snaps to the screen's edges, and comes off them. For a press of the left button.
///
/// Said to be a press on the system's title bar (`WM_NCLBUTTONDOWN`), it would come back to the app
/// as one on its own. The command that such a press ends in does not. It is posted, since GPUI is
/// not done with the press, and moving takes until the button is let go.
pub fn move_with_pointer(window: HWND) {
    // SAFETY: both take numbers alone, for the app's own window on its own thread.
    let moved = unsafe {
        // GPUI has the pointer's moves sent to the window while a button is down.
        let _ = ReleaseCapture();
        let by_its_title_bar = WPARAM((SC_MOVE | HTCAPTION) as usize);
        PostMessageW(Some(window), WM_SYSCOMMAND, by_its_title_bar, LPARAM(0))
    };
    if let Err(error) = moved {
        eprintln!("window\tcould not be moved: {error}");
    }
}

/// Gives `window`, which fills the screen, the place and size it had before.
pub fn give_back_size(window: HWND) {
    // SAFETY: takes a number, for the app's own window. Whether it was shown before is no matter.
    let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
}
