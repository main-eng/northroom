//! The person's devices are one set. Two that pair know each other from then on, and each tells
//! the other of the rest: a phone that reads a new computer's code tells that computer of the
//! laptop, and the laptop of it, so nothing is paired twice and every device lists every computer.
//!
//! What is told is all a device knows (`Set`): itself first, then the others, then those the
//! person took out. It is told on every link whose other side takes it, once and again when it
//! changed. Who may change the set here is who may work here already: a device this computer lets
//! in, and the computer the person just paired this one with (`Service::hears_set`).
//!
//! Nothing here is kept twice. Who is let in and who was taken out is in `devices`, and the
//! computers this one reaches are in `reach`; a set is made from the two when it is told.

use serde::{Deserialize, Serialize};

/// Where a computer is reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct At {
    /// The public key it is dialled by, as hex. A computer has another that it dials with.
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    /// Its addresses on its own networks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<String>,
}

/// A device of the person's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The public key it dials others with, as hex, by which it is let in.
    pub key: String,
    pub name: String,
    /// When it was paired last, in milliseconds since 1970; 0 when that was before devices were a
    /// set.
    #[serde(default)]
    pub joined: u64,
    /// Where it is reached, for a computer that others may dial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<At>,
}

/// A device the person took out. It is remembered, or one that had not heard yet would bring it
/// back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gone {
    /// The key it was let in by.
    pub key: String,
    /// When, in milliseconds since 1970. Pairing it again later than this brings it back.
    pub when: u64,
}

/// The person's devices, as one of them knows them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Set {
    /// The device that says so is the first; the rest are in the order of their keys.
    pub members: Vec<Member>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Gone>,
}

impl Set {
    /// `own` and `others`, each once.
    pub fn of(own: Member, mut others: Vec<Member>, gone: Vec<Gone>) -> Self {
        others.sort_by(|one, other| one.key.cmp(&other.key));
        let mut members = vec![own];
        members.extend(others);
        Self { members, gone }
    }

    /// The device that says so.
    pub fn teller(&self) -> Option<&Member> {
        self.members.first()
    }

    /// When the device with `key` was taken out, if it was.
    pub fn left(&self, key: &str) -> Option<u64> {
        let left = self.gone.iter().filter(|gone| gone.key == key);
        left.map(|gone| gone.when).max()
    }
}

/// Now, in milliseconds since 1970.
pub fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
}
