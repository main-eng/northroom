//! The drive's folder on this computer: which one it is, file facts, watching and undo.

pub(crate) mod file_stat;
pub mod history;
pub(crate) mod replace;
pub mod selection;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod trash;
pub(crate) mod watch;
