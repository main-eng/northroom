//! What is said while an agent is got ready before there is a conversation with it: the app
//! starts `northroom-bridge --prepares <agent> --keeps-in <folder>` for each agent a person picks
//! as they first open it, and the person is signed in to it there, with nothing for them to
//! install and no terminal (ADR-0021).
//!
//! The bridge says how it stands (`Stands`), a JSON object a line on its standard output, each
//! time that changes. The app writes a line to its standard input to have the person signed in
//! (`SIGN_IN`) when they ask. The bridge ends once the agent is ready or can't be, and when the app
//! closes its input.

use serde_json::{json, Value};

/// The line that has the person signed in, by the agent's own first way of it.
pub const SIGN_IN: &str = "sign-in";

/// How an agent that is being got ready stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// What it needs is being fetched and started: how many hundredths have come, where that is
    /// known.
    Getting(Option<u8>),
    /// It wants the person signed in, and waits for them to ask for it. `why` the last try came
    /// to nothing, when there was one.
    SignedOut { why: Option<String> },
    /// The person is signing in, in their browser. `said` is what the agent's program last said
    /// of it, such as a code to type there.
    SigningIn { said: Option<String> },
    /// A conversation with it can begin.
    Ready,
    /// It can't be got ready, and why.
    Failed(String),
}

impl Stands {
    /// It as the line that says it, its end included.
    pub fn line(&self) -> String {
        let said = match self {
            Self::Getting(part) => json!({ "getting": part }),
            Self::SignedOut { why } => json!({ "signed-out": why }),
            Self::SigningIn { said } => json!({ "signing-in": said }),
            Self::Ready => json!({ "ready": true }),
            Self::Failed(why) => json!({ "failed": why }),
        };
        format!("{said}\n")
    }

    /// What `line` says. `None` for one that says nothing this knows.
    pub fn read(line: &str) -> Option<Self> {
        let said: Value = serde_json::from_str(line).ok()?;
        let (name, value) = said.as_object()?.iter().next()?;
        let text = || value.as_str().map(str::to_owned);
        Some(match name.as_str() {
            "getting" => Self::Getting(value.as_u64().map(|part| part.min(100) as u8)),
            "signed-out" => Self::SignedOut { why: text() },
            "signing-in" => Self::SigningIn { said: text() },
            "ready" => Self::Ready,
            "failed" => Self::Failed(text()?),
            _ => return None,
        })
    }

    /// Whether the bridge has nothing more to say after it.
    pub fn is_last(&self) -> bool {
        matches!(self, Self::Ready | Self::Failed(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_an_agent_stands_is_read_as_it_was_said() {
        for stands in [
            Stands::Getting(None),
            Stands::Getting(Some(50)),
            Stands::SignedOut { why: None },
            Stands::SignedOut {
                why: Some("Login failed".to_owned()),
            },
            Stands::SigningIn { said: None },
            Stands::SigningIn {
                said: Some("Code: AB-12".to_owned()),
            },
            Stands::Ready,
            Stands::Failed("No network.".to_owned()),
        ] {
            let line = stands.line();
            assert!(line.ends_with('\n'));
            assert_eq!(Stands::read(&line), Some(stands));
        }
        for other in ["", "{}", "[]", "7", r#"{"else": 1}"#, r#"{"failed": 1}"#] {
            assert_eq!(Stands::read(other), None, "{other}");
        }
        let over = Stands::read(r#"{"getting": 700}"#);
        assert_eq!(over, Some(Stands::Getting(Some(100))));
    }
}
