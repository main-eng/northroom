//! A paired phone's view of the running sessions. The phone connects to this computer over
//! `northroom-link`, lists what `sessions` lists, watches one terminal's screen and types into
//! it. Nothing is stored or run anywhere but here: the phone is a second screen and keyboard.
//!
//! This module holds the rules: which device may connect (`devices`, `pairing`, `set`), what each
//! message means (`protocol`, written down for other people's devices in `docs/phone-link.md`),
//! what a watched terminal looks like (`screen`), what a file's pages and tables look like (`pages`, `tables`),
//! how a page (Markdown) is typed in as it is laid out (`blocks`),
//! how an HTML file runs as a live page in a device's web view (`live`), the theme a device
//! dresses in (`dress`) and what to answer (`service`). `northroom-link`
//! only carries the bytes.

pub mod alike;
pub mod app;
pub mod blocks;
pub mod bytes;
pub mod change;
pub mod charts;
pub mod code;
pub mod colours;
pub mod devices;
pub mod diagrams;
pub mod done;
pub mod dress;
pub mod folders;
pub mod host;
pub mod install;
pub mod live;
pub mod logs;
pub mod notice;
pub mod pages;
pub mod pairing;
pub mod pictures;
pub mod protocol;
pub mod reach;
pub mod review;
pub mod run;
pub mod screen;
pub mod service;
pub mod set;
pub mod stay;
pub mod tables;
