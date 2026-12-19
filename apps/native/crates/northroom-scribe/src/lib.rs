//! The scribe: a small program that turns what the microphone heard into words (ADR-0022), so
//! a person says what they would have typed. The speech model runs on this computer, in this
//! program, and nothing that was said leaves it.
//!
//! The app records and the scribe writes down. It is a program of its own because the model
//! and its engine are a third of a gigabyte of memory and a fault in them must not end the
//! app: the app starts the scribe when the microphone is first pressed and lets it go a little
//! after, and the memory goes with it.
//!
//! # What the scribe and the app say
//!
//! The app starts `northroom-scribe --keeps-in <folder>` and speaks with it over its standard
//! input and output (`wire`). The scribe reports a line at a time:
//!
//! - `fetching <got> <of>` while it downloads the model's file into the folder, in bytes,
//!   the first time it is started (`fetch`);
//! - `ready` once the model is loaded;
//! - `heard <words>` for each thing it was given to hear, in the order given, each heard
//!   whole and in halves so that words the model left out one way are not lost (`twice`);
//! - `failed <why>` when the model could not be fetched or loaded, after which it ends, or
//!   when something given could not be heard.
//!
//! The app orders one thing: `hear <count>` on a line, then that many samples, each four
//! bytes (a 32-bit float, little-endian), of one channel at 16,000 a second. It may order
//! before `ready`. The scribe ends when its input closes.
//!
//! Nothing said is put in a file, unless the person made a folder to keep it in (`said`).
//! The model leans towards the words a person wrote in a file beside its folder (`terms`).

pub mod model;
pub mod said;
pub mod sound;
pub mod terms;
pub mod twice;
pub mod wire;

#[cfg(feature = "program")]
pub mod engine;
#[cfg(feature = "program")]
pub mod fetch;
#[cfg(feature = "program")]
pub mod run;

/// The name the scribe's program is started under.
pub const PROGRAM: &str = "northroom-scribe";
/// The argument before the folder the scribe keeps the model's files in.
pub const KEEPS_IN: &str = "--keeps-in";
