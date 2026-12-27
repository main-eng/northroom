//! `northroom-host` is Northroom with no window (ADR-0019): the core, linked without a shell.
//! What it does is the core's (`northroom_core::remote::host`); `northroom-host` alone says
//! how it is used.
//!
//! On Windows it is a program of windows that opens none: Windows gives any other a console, which
//! would show on the screen for as long as it runs.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    northroom_core::remote::host::run(&arguments)
}
