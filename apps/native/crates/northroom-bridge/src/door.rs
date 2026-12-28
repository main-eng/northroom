//! The way in to a running bridge for another program of the person's: a socket, or on Windows
//! a pipe. The app's tools are called through one (`tools`), and an agent's voice is reached
//! through another (`voice`).

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
pub(crate) use unix::{enter, Door, Stream};
#[cfg(windows)]
pub(crate) use windows::{enter, Door, Stream};
