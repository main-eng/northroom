//! The bridge: a small program that runs an agent for one session and speaks the Agent Client
//! Protocol to it (ADR-0021), so the app shows the session as a conversation it draws itself
//! and the person answers the agent with the app's own controls.
//!
//! The bridge runs where a session's command runs, in the session's terminal, so the session
//! is listed, kept and ended like any other, and its agent goes on working while the app is
//! away (ADR-0017). It starts the agent as its own child and talks to it over the child's
//! standard input and output, a JSON message a line (`wire`, `client`).
//!
//! # What the bridge and the app say
//!
//! This is an outside contract: a bridge started by an older app goes on under a newer one,
//! so nothing here changes meaning. A side skips what it does not know.
//!
//! - **The bridge keeps a log** (`log`), a file of its own for each conversation, a JSON
//!   object a line: `{"sent": …}` for each message it sent the agent, `{"got": …}` for each
//!   the agent sent it, both as they went over the wire, and `{"note": …}` for what the
//!   bridge has to say itself. The app reads the conversation from that file and nothing else.
//! - **The bridge reports** the conversation's id and what the session is doing through the
//!   terminal, in the escape sequence every session's agent reports through (OSC 6973), so the
//!   app's lists, marks and notifications need nothing new.
//! - **The app orders** (`order`) by writing a JSON object a line to the terminal: what the
//!   person said, which of the agent's choices they picked, an option they changed, or to stop.
//! - **The app says what the conversation starts with** in the bridge's arguments: options of
//!   the agent's (`SETS`), set before anything is said in a conversation the bridge opens, and
//!   folders besides the session's that the agent works in too (`ADDS`), named as it opens.
//!   A new conversation also starts with the model and effort the person last picked (`next`).
//!
//! - **The bridge gets an agent ready** before there is a conversation with it (`PREPARES`,
//!   `prepare`): it fetches what the agent needs, says how far that has come, and signs the
//!   person in when they ask, each a JSON object a line on its standard output and input.
//! - **The bridge asks the app** to do what the agent calls one of the app's own tools for
//!   (`tools`, `desk`), through the terminal as it reports; the app answers with an order.
//!
//! - **The bridge joins a call** to the conversation (`voice`), for an agent with a voice of its
//!   own: the app orders it with what the device that calls offers, and the log says the answer.
//!
//! It is the same bridge on macOS, Linux and Windows. What the systems do differently is in
//! `programs`, `tty`, `door` and `tidy::uses`, each with a file or a part for each.

pub mod calendar;
pub mod guide;
pub mod log;
pub mod next;
pub mod order;
pub mod prepare;
pub mod registry;
pub mod wire;

pub mod attach;
pub mod client;
mod desk;
pub mod door;
mod node;
pub mod preparing;
mod programs;
mod ready;
pub mod run;
mod settled;
mod sign_in;
pub mod start;
pub mod tidy;
pub mod tools;
mod trust;
mod tty;
pub mod voice;
pub mod words;

pub use programs::{plain, plainly, resolved, whole_path};

/// The name the bridge's program is started under.
pub const PROGRAM: &str = "northroom-bridge";
/// The argument before the folder the bridge keeps its files in.
pub const KEEPS_IN: &str = "--keeps-in";
/// The argument before the id of a conversation the bridge takes up again.
pub const RESUMES: &str = "--resumes";
/// The argument before an option of the agent's that its conversation starts with, as the
/// option's id, `=` and the value it is set to (`--sets mode=plan`); once for each option.
pub const SETS: &str = "--sets";
/// The argument before a folder the agent works in besides the session's, by its whole path
/// (`--adds /Users/me/notes`); once for each folder.
pub const ADDS: &str = "--adds";
/// The argument before an agent of the registry's that is to be got ready and signed in to, with
/// no conversation (`prepare`).
pub const PREPARES: &str = "--prepares";
/// The argument before the socket the app's tools are done through, when the agent starts this
/// program to have them (`tools`): it then runs no agent.
pub const TOOLS: &str = "--tools";
