//! The way in to a running bridge for another program of the person's: a socket, or on Windows
//! a pipe. The app's tools are called through one (`tools`), an agent's voice is reached through
//! another (`voice`), and a second start of the app reaches the window that is open through a
//! third, which is the app's own (`northroom_core::second_start`).

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
pub use unix::{address, enter, Door, Stream};
#[cfg(windows)]
pub use windows::{address, enter, Door, Stream};
