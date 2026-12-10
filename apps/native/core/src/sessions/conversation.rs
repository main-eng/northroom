//! A session shown as a conversation: what was said in it, read from its agent's own history
//! (`sessions::history`) and kept read for everything that shows it (`readings`), laid out as
//! marks a shell draws (`layout`), only the parts in view (`view`), with the places in them a
//! press acts on (`hit`). `screen` holds the ones on screen and keeps them read, and says
//! which face each session shows by the one rule for it (`shows`); a shell asks for what to
//! draw through `ffi`.
//!
//! The session is still a terminal (ADR-0005): nothing here starts or drives an agent, and a
//! session whose agent keeps no history that can be read shows its terminal as before.

pub mod commands;
pub mod ffi;
pub mod hit;
pub mod layout;
pub mod readings;
mod screen;
pub mod select;
pub mod shows;
pub mod view;

pub(crate) use screen::{flip, shows_terminal};
