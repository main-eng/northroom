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
//!   options.
//! - `{"mode":"plan"}`: the person changed the agent's mode.
//! - `{"stop":true}`: the agent is to stop what it is doing.
//! - `{"earlier":"3f2a…"}`: the person picked this earlier conversation of the agent's, by
//!   the agent's id for it, to go on with in place of the one open.
//! - `{"fresh":true}`: the person cleared the conversation: the agent is to begin a new one
//!   in place of the one open, with nothing of what was said in it.

use serde_json::{json, Value};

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
    Earlier(String),
    Fresh,
}

impl Order {
    /// The order as the line that says it, its end included. A line end comes first too, so
    /// that keys which reached the terminal before it (a phone's, which mean nothing to the
    /// bridge) are a line of their own, passed over, and not the start of this one.
    pub fn line(&self) -> String {
        let said = match self {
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
            Self::Earlier(session) => json!({ "earlier": session }),
            Self::Fresh => json!({ "fresh": true }),
        };
        format!("\n{said}\n")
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
            "earlier" => Some(Self::Earlier(given.as_str()?.to_owned())),
            "fresh" => Some(Self::Fresh),
            _ => None,
        }
    }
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
            Order::Earlier("3f2a-theirs".to_owned()),
            Order::Fresh,
        ];
        for order in orders {
            let line = order.line();
            // One line, however many the words said have, with a line end either side.
            assert!(line.starts_with('\n') && line.ends_with('\n'), "{line}");
            assert_eq!(line.trim().matches('\n').count(), 0, "{line}");
            assert_eq!(Order::read(&line), Some(order));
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
