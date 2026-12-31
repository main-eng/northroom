//! What the app orders the bridge to do, a JSON object a line written to the session's
//! terminal:
//!
//! - `{"say":{"text":"…","files":["/a/path"]}}`: the person said this, with these files.
//! - `{"answer":{"request":7,"option":"allow-once"}}`: the person picked this of the choices
//!   the agent gave in its request 7; `"option":null` when they picked none.
//! - `{"reply":{"request":8,"content":{"question_0":"Blue"}}}`: the person answered the
//!   questions the agent asked in its request 8, each by the name the agent gave its field;
//!   `"content":null` when they answered none.
//! - `{"set":{"option":"model","value":"opus"}}`: the person changed one of the agent's
//!   options; `"value":true` or `false` for one the agent turns on and off.
//! - `{"mode":"plan"}`: the person changed the agent's mode.
//! - `{"stop":true}`: the agent is to stop what it is doing, and so is every agent it started
//!   that is still at work.
//! - `{"stop-agent":"a8e3…"}`: the agent it started that runs in this session is to stop.
//! - `{"earlier":"3f2a…"}`: the person picked this earlier conversation of the agent's, by
//!   the agent's id for it, to go on with in place of the one open.
//! - `{"fresh":true}`: the person cleared the conversation: the agent is to begin a new one
//!   in place of the one open, with nothing of what was said in it.
//! - `{"sign-in":"chat-gpt"}`: the person picked this of the agent's ways of signing in to
//!   it, by the agent's id for the way, which the bridge listed for them.
//! - `{"sign-out":true}`: the agent is to sign the person out of their account.
//! - `{"back":"before:6f1c…"}`: the conversation is to go back to before something the person
//!   said, by the agent's id for that place (`client`, `session/rewind`): the agent forgets
//!   what was said from there on, and leaves every file as it is.
//! - `{"call":{"id":"5c1e…","offer":"v=0…"}}`: the person calls the agent, to talk with it in its
//!   own voice (`voice`): the call's id, which whoever calls gave it, and what their device
//!   offers to connect it by (SDP).
//! - `{"hang-up":"5c1e…"}`: that call is to end.
//! - `{"done":{"request":3,"done":{}}}`: the app did what the bridge asked in its request 3 (`desk`),
//!   with what came of it; `"wrong":"…"` says why it did not.
//!
//! The line is written so that a shell would do nothing with it (`inert`): the bridge shares
//! the terminal with the shell that started it, which reads what the bridge left unread when
//! the bridge ends.

use serde_json::{json, Value};
use std::fmt::Write as _;

/// The letters, besides those of the alphabet and digits, an order's line holds as they are:
/// what JSON is written with, and what no shell acts on. Any other is written by its number.
const PLAIN: &str = " \"{}[]:,.\\-_/+";

/// What an order's line ends with. A console of Windows' hands a program no line end, only the
/// return that the key for one makes ("Ignore Escape and Newline chars", its `GetChar`).
const LINE_END: char = if cfg!(windows) { '\r' } else { '\n' };

/// One order.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Say {
        text: String,
        files: Vec<String>,
    },
    Answer {
        request: Value,
        option: Option<String>,
    },
    Reply {
        request: Value,
        content: Option<Value>,
    },
    Set {
        option: String,
        value: Value,
    },
    Mode(String),
    Stop,
    /// Stop the agent the agent started that runs in this session.
    StopAgent(String),
    Earlier(String),
    Fresh,
    /// Sign in to the agent this way, by the agent's id for it.
    SignIn(String),
    SignOut,
    /// Go back to before something the person said, by the agent's id for that place.
    Back(String),
    /// Call the agent, by an id of the caller's for the call and what their device offers.
    Call {
        id: String,
        offer: String,
    },
    /// End the call with this id.
    HangUp(String),
    /// The app did what the bridge asked of it in this request, or says in `done` why not.
    Done {
        request: u64,
        done: Value,
    },
}

impl Order {
    /// The order as the line that says it, its end included. A line end comes first too, so
    /// that keys which reached the terminal before it (a phone's, which mean nothing to the
    /// bridge) are a line of their own, passed over, and not the start of this one.
    pub fn line(&self) -> String {
        let said = self.said();
        // A console takes what is written to it for keys pressed: what no keyboard has goes by
        // its number.
        let said = match cfg!(windows) {
            true => in_ascii(&said.to_string()),
            false => inert(&said.to_string()),
        };
        format!("{LINE_END}{said}{LINE_END}")
    }

    /// What kind of order it is, for a program's own output: what is in one may be a code the
    /// person signs in with.
    pub fn kind(&self) -> String {
        let said = self.said();
        let kind = said.as_object().and_then(|said| said.keys().next());
        kind.cloned().unwrap_or_default()
    }

    /// The order as the one thing its line holds: its kind, and what is in it.
    fn said(&self) -> Value {
        match self {
            Self::Say { text, files } => json!({ "say": { "text": text, "files": files } }),
            Self::Answer { request, option } => {
                json!({ "answer": { "request": request, "option": option } })
            }
            Self::Reply { request, content } => {
                json!({ "reply": { "request": request, "content": content } })
            }
            Self::Set { option, value } => json!({ "set": { "option": option, "value": value } }),
            Self::Mode(mode) => json!({ "mode": mode }),
            Self::Stop => json!({ "stop": true }),
            Self::StopAgent(session) => json!({ "stop-agent": session }),
            Self::Earlier(session) => json!({ "earlier": session }),
            Self::Fresh => json!({ "fresh": true }),
            Self::SignIn(way) => json!({ "sign-in": way }),
            Self::SignOut => json!({ "sign-out": true }),
            Self::Back(place) => json!({ "back": place }),
            Self::Call { id, offer } => json!({ "call": { "id": id, "offer": offer } }),
            Self::HangUp(id) => json!({ "hang-up": id }),
            Self::Done { request, done } => {
                json!({ "done": { "request": request, "done": done } })
            }
        }
    }

    /// The order `line` says. `None` for a line that says none: anything else that reaches the
    /// terminal is passed over.
    pub fn read(line: &str) -> Option<Self> {
        let said: Value = serde_json::from_str(line.trim()).ok()?;
        let (name, given) = said.as_object()?.iter().next()?;
        match name.as_str() {
            "say" => say(given),
            "answer" => answer(given),
            "reply" => reply(given),
            "set" => set(given),
            "mode" => Some(Self::Mode(given.as_str()?.to_owned())),
            "stop" => Some(Self::Stop),
            "stop-agent" => Some(Self::StopAgent(given.as_str()?.to_owned())),
            "earlier" => Some(Self::Earlier(given.as_str()?.to_owned())),
            "fresh" => Some(Self::Fresh),
            "sign-in" => Some(Self::SignIn(given.as_str()?.to_owned())),
            "sign-out" => Some(Self::SignOut),
            "back" => Some(Self::Back(given.as_str()?.to_owned())),
            "call" => Some(Self::Call {
                id: given.get("id")?.as_str()?.to_owned(),
                offer: given.get("offer")?.as_str()?.to_owned(),
            }),
            "hang-up" => Some(Self::HangUp(given.as_str()?.to_owned())),
            "done" => Some(Self::Done {
                request: given.get("request")?.as_u64()?,
                done: given.get("done").cloned().unwrap_or(Value::Null),
            }),
            _ => None,
        }
    }
}

/// The JSON `said` with every letter a shell could act on written by its number (`\u0060`
/// for a backtick), which reads back as the same JSON: such a letter is only ever inside a
/// string. What the person says may hold a command in backticks or after a `$`, and a shell
/// handed the line would run it; like this the shell finds one word it does not know.
pub(crate) fn inert(said: &str) -> String {
    let mut line = String::with_capacity(said.len());
    for letter in said.chars() {
        if !letter.is_ascii() || letter.is_ascii_alphanumeric() || PLAIN.contains(letter) {
            line.push(letter);
        } else {
            let _ = write!(line, "\\u{:04x}", u32::from(letter));
        }
    }
    line
}

/// `inert` with every letter outside ASCII written by its number too: what the app reads may be
/// cut between two of its bytes, and one of them alone can end an escape.
pub(crate) fn in_ascii(said: &str) -> String {
    let mut line = String::with_capacity(said.len());
    for letter in inert(said).chars() {
        if letter.is_ascii() {
            line.push(letter);
            continue;
        }
        for half in letter.encode_utf16(&mut [0; 2]) {
            let _ = write!(line, "\\u{half:04x}");
        }
    }
    line
}

fn say(given: &Value) -> Option<Order> {
    let files = given.get("files").and_then(Value::as_array);
    Some(Order::Say {
        text: given.get("text")?.as_str()?.to_owned(),
        files: files
            .into_iter()
            .flatten()
            .filter_map(|file| file.as_str().map(str::to_owned))
            .collect(),
    })
}

fn answer(given: &Value) -> Option<Order> {
    Some(Order::Answer {
        request: given.get("request")?.clone(),
        option: given
            .get("option")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn reply(given: &Value) -> Option<Order> {
    Some(Order::Reply {
        request: given.get("request")?.clone(),
        content: given
            .get("content")
            .filter(|content| content.is_object())
            .cloned(),
    })
}

fn set(given: &Value) -> Option<Order> {
    Some(Order::Set {
        option: given.get("option")?.as_str()?.to_owned(),
        value: given.get("value")?.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_reads_back_from_the_line_that_says_it() {
        let orders = [
            Order::Say {
                text: "Sort the receipts\nby month".to_owned(),
                files: vec!["/Users/someone/a b.png".to_owned()],
            },
            Order::Answer {
                request: json!(7),
                option: Some("allow-once".to_owned()),
            },
            Order::Answer {
                request: json!("r-1"),
                option: None,
            },
            Order::Reply {
                request: json!(8),
                content: Some(json!({ "question_0": "Blue", "question_1": ["a", "b"] })),
            },
            Order::Reply {
                request: json!(9),
                content: None,
            },
            Order::Set {
                option: "model".to_owned(),
                value: json!("opus"),
            },
            Order::Mode("plan".to_owned()),
            Order::Stop,
            Order::StopAgent("a8e3a7407ac71c41d".to_owned()),
            Order::Earlier("3f2a-theirs".to_owned()),
            Order::Fresh,
            Order::SignIn("chat-gpt".to_owned()),
            Order::SignOut,
            Order::Back("before:6f1c-4e2a".to_owned()),
            Order::Call {
                id: "5c1e".to_owned(),
                offer: "v=0\r\na=ice-pwd:x+/y\r\n".to_owned(),
            },
            Order::HangUp("5c1e".to_owned()),
        ];
        for order in orders {
            let line = order.line();
            // One line, however many the words said have, with a line end either side.
            let words = line.strip_prefix(LINE_END).expect("a line end");
            let words = words.strip_suffix(LINE_END).expect("a line end");
            assert!(!words.contains(['\n', '\r']), "{line}");
            assert!(cfg!(unix) || line.is_ascii(), "{line}");
            assert_eq!(Order::read(&line), Some(order));
        }
    }

    #[test]
    fn an_order_s_kind_says_nothing_of_what_is_in_it() {
        let code = Order::Reply {
            request: json!(7),
            content: Some(json!({ "code": "AB-12" })),
        };
        assert_eq!(
            (code.kind(), Order::Stop.kind()),
            ("reply".into(), "stop".into())
        );
    }

    #[test]
    fn an_order_s_line_is_nothing_a_shell_acts_on() {
        // The bridge ended as this was sent: the shell after it read the line and ran the
        // command in backticks (2026-12-11, found in review).
        let said = "why does `rm -rf build` fail? $(id) $HOME !! 'a' \"b\" c:\\d; e & f | g > h < i * ? ~ # % ^ (j) =k é 👍";
        let order = Order::Say {
            text: said.to_owned(),
            files: vec!["/tmp/a `b` $c.png".to_owned()],
        };
        let line = order.line();
        for acted_on in "`$!';&|<>()*?~#%^=".chars() {
            assert!(!line.contains(acted_on), "{acted_on} in {line}");
        }
        assert_eq!(Order::read(&line), Some(order));
        // What a shell does not act on is written as it is.
        let plain = Order::Say {
            text: "Sort the receipts by month, é".to_owned(),
            files: Vec::new(),
        };
        assert!(plain.line().contains("Sort the receipts by month, "));
        assert!(cfg!(windows) || plain.line().contains('é'));
        let line = in_ascii(&json!("é 🧾").to_string());
        assert_eq!(line, r#""\u00e9 \ud83e\uddfe""#);
        assert_eq!(serde_json::from_str::<String>(&line).expect("JSON"), "é 🧾");
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_handed_an_order_s_line_runs_nothing_of_it() {
        let folder = tempfile::tempdir().expect("folder");
        let made = folder.path().join("made");
        let order = Order::Say {
            text: format!(
                "why does `touch {0}` fail? $(touch {0}); touch {0}\ntouch {0}",
                made.display()
            ),
            files: Vec::new(),
        };
        for shell in ["sh", "bash", "zsh"] {
            let ran = std::process::Command::new(shell)
                .arg("-c")
                .arg(order.line())
                .stdin(std::process::Stdio::null())
                .output();
            // A shell that is not on this computer checks nothing.
            if ran.is_ok() {
                assert!(!made.exists(), "{shell} ran it");
            }
        }
    }

    #[test]
    fn what_is_no_order_is_passed_over() {
        for line in [
            "",
            "ls -la",
            "{}",
            "[1]",
            r#"{"dance":true}"#,
            r#"{"say":{}}"#,
        ] {
            assert_eq!(Order::read(line), None, "{line}");
        }
    }
}
