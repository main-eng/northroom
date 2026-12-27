//! The keeper on Windows. What it says and does is what it says and does elsewhere; what differs
//! is the system: a console in a terminal's place (ConPTY), threads that wait where `poll` does,
//! and no `fork` to leave whoever started it by.

mod console;
pub mod keep;
pub mod link;
mod process;
mod socket;
