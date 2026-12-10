//! A session shown as a conversation: what was said in it, read from its agent's own history
//! (`sessions::history`) and kept read for everything that shows it (`readings`), laid out as
//! marks a shell draws (`layout`), with the places in them a press acts on (`hit`).
//!
//! The session is still a terminal (ADR-0005): nothing here starts or drives an agent, and a
//! session whose agent keeps no history that can be read shows its terminal as before.

pub mod hit;
pub mod layout;
pub mod readings;
