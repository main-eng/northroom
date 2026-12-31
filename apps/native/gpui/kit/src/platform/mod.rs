//! Platform services, one module per platform, each with the same calls: font tables, app
//! folders, file kind names, image and video thumbnails, the OS version, and files on the
//! clipboard (`write_files`), in the share sheet (`share`, not on Linux) and in the file manager
//! (`reveal`), and what the system does with selected words (`words`). macOS adds Finder tags and the file index. Code shared by Windows and Linux lives
//! in `portable`.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
// On macOS `portable` is built only for its tests.
#[cfg(any(test, not(target_os = "macos")))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;
// A web address is opened through this; unattended runs open none.
mod address;
// A file goes to its own application through this.
mod application;
// Every copy and paste goes through this; unattended runs use a check's own clipboard.
mod clipboard;
// A picture's file as the bytes a copied picture is.
mod picture;
mod system;
// The tray icon's menu, on platforms that have one.
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod tray;
// What the system does with selected words; unattended runs open no panel.
mod words;

pub use address::{follow_address, open_address};
pub use application::open_in_application;
pub use clipboard::{
    COPIES_PICTURES, ClaimedClipboard, clipboard_holds_files, clipboard_holds_paste,
    clipboard_picture, copy_picture, read_clipboard, read_clipboard_files, write_clipboard,
    write_clipboard_files,
};
pub(crate) use clipboard::{catch_copy, is_catching, stop_catching};
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use tray::{TrayMenu, TrayRow};
#[cfg(target_os = "windows")]
pub use windows::*;
pub use words::{selected_in_a_web_page, send_words, system_sends};

#[cfg(test)]
mod tests {
    /// Windows reads a WebP file only with an extension GitHub's machines do not have.
    #[test]
    fn a_themes_painting_is_read_on_every_system() {
        let painting = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../core/assets/skins/Glasshouse.nrskin/night.webp"
        );
        let read = super::image_thumbnail(painting, 64).expect("the painting is read");
        assert_eq!(read.width.max(read.height), 64);
        assert_eq!(read.bgra.len() as u32, read.width * read.height * 4);
    }
}
