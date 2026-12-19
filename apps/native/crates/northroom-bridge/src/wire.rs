//! The protocol's messages as JSON-RPC 2.0: requests that are answered, notices that are not,
//! and the answers, each one JSON object on a line of its own.

use serde_json::{json, Value};

/// The code that says a method is not one the answering side has.
const NOT_OFFERED: i64 = -32601;

/// A request numbered `id`.
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// A notice, which nothing answers.
pub fn notice(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// The answer to the request numbered `id`.
pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The answer to a request for something this side does not offer.
pub fn refusal(id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": NOT_OFFERED, "message": "Method not found" },
    })
}

/// The code an agent answers with when the person is to sign in to it first.
pub const NOT_SIGNED_IN: i64 = -32000;

/// The code that says a request was given up because it was asked to stop.
const CANCELLED: i64 = -32800;

/// Whether `error` says its request was stopped, as asked, rather than that it failed.
pub fn is_cancelled(error: &Value) -> bool {
    error.get("code").and_then(Value::as_i64) == Some(CANCELLED)
}

/// The code that says a request asks for something in a way this side does not take.
const NOT_TAKEN: i64 = -32602;

/// The answer to a request this side offers, asked in a way it does not take.
pub fn not_taken(id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": NOT_TAKEN, "message": "Invalid params" },
    })
}

/// One message as the kind it is.
#[derive(Debug, PartialEq)]
pub enum Heard<'a> {
    Request {
        id: &'a Value,
        method: &'a str,
        params: &'a Value,
    },
    Notice {
        method: &'a str,
        params: &'a Value,
    },
    Result {
        id: &'a Value,
        result: &'a Value,
    },
    Failure {
        id: &'a Value,
        error: &'a Value,
    },
}

/// What kind of message `message` is. `None` for one that is none of them.
pub fn heard(message: &Value) -> Option<Heard<'_>> {
    const NOTHING: &Value = &Value::Null;
    let id = message.get("id").filter(|id| !id.is_null());
    let method = message.get("method").and_then(Value::as_str);
    let params = message.get("params").unwrap_or(NOTHING);
    match (id, method) {
        (Some(id), Some(method)) => Some(Heard::Request { id, method, params }),
        (None, Some(method)) => Some(Heard::Notice { method, params }),
        (Some(id), None) => Some(answer(id, message)),
        (None, None) => None,
    }
}

fn answer<'a>(id: &'a Value, message: &'a Value) -> Heard<'a> {
    const NOTHING: &Value = &Value::Null;
    match message.get("error") {
        Some(error) => Heard::Failure { id, error },
        None => Heard::Result {
            id,
            result: message.get("result").unwrap_or(NOTHING),
        },
    }
}

/// The number a request of this side's was given, when `id` is one.
pub fn number(id: &Value) -> Option<u64> {
    id.as_u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_message_reads_as_the_kind_it_is() {
        let asked = request(4, "session/prompt", json!({ "sessionId": "a" }));
        assert!(matches!(
            heard(&asked),
            Some(Heard::Request {
                method: "session/prompt",
                ..
            })
        ));
        let told = notice("session/cancel", json!({ "sessionId": "a" }));
        assert!(matches!(
            heard(&told),
            Some(Heard::Notice {
                method: "session/cancel",
                ..
            })
        ));
        let done = result(&json!(4), json!({ "stopReason": "end_turn" }));
        assert!(matches!(heard(&done), Some(Heard::Result { .. })));
        assert!(matches!(
            heard(&refusal(&json!("x"))),
            Some(Heard::Failure { .. })
        ));
        assert_eq!(heard(&json!({ "jsonrpc": "2.0" })), None);
        // A null id is no id: such a message with a method is a notice.
        let odd = json!({ "id": null, "method": "session/update" });
        assert!(matches!(heard(&odd), Some(Heard::Notice { .. })));
    }
}
