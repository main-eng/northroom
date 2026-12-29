//! The platform-neutral page host: a drive HTML file as a live page (`HtmlPage`), and picture
//! encoding. The Mac uses WebKit (`crate::mac`). Windows and Linux
//! use WebView2 and WebKitGTK under the same names (`crate::elsewhere`); there a live page is
//! shown as pictures and receives forwarded input (`Input`).

#[cfg(target_os = "macos")]
pub use crate::mac::{HtmlPage, SEAL_PROBE, Said, Shown, TabEvent, WebTab, decode, png};

#[cfg(not(target_os = "macos"))]
pub use crate::elsewhere::{Button, Drawing, HtmlPage, Input, Modifiers, Said, decode, png};
