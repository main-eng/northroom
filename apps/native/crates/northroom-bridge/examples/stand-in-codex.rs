//! A stand-in for Codex's own program, as its adapter runs it (`codex app-server`), with nothing
//! behind it, for checking calls without a real account (`northroom_bridge::voice`). It answers
//! every request, is signed in to a ChatGPT account and has a voice. Called, it answers with
//! `answer to` and the offer; then the person has said `Hello`, which it does a turn for, and
//! `Thanks`, which its voice alone answers. Started for anything else, it says the arguments it
//! was started with.

use serde_json::{json, Value};
use std::io::{BufRead, Write};

fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

/// Tells of `method` in the conversation `thread`.
fn tell(thread: &Value, method: &str, mut params: Value) {
    params["threadId"] = thread.clone();
    say(&json!({ "method": method, "params": params }));
}

/// The person's words `text` begin, and once they are whole are written down.
fn hears(thread: &Value, text: &str, meanwhile: impl Fn()) {
    let item = json!({ "type": "transcriptSegment", "role": "user", "text": "" });
    tell(
        thread,
        "thread/realtime/item/started",
        json!({ "item": item }),
    );
    meanwhile();
    let whole = json!({ "role": "user", "text": text });
    tell(thread, "thread/realtime/transcript/done", whole);
}

fn called(thread: &Value, offer: &Value) {
    let answer = format!("answer to {}", offer.as_str().unwrap_or(""));
    tell(thread, "thread/realtime/sdp", json!({ "sdp": answer }));
    hears(thread, "Hello", || {
        let hands = json!({ "type": "handoff_request", "input_transcript": "Hello" });
        tell(
            thread,
            "thread/realtime/itemAdded",
            json!({ "item": hands }),
        );
        let turn = json!({ "turn": { "id": "turn-1" } });
        tell(thread, "turn/started", turn.clone());
        tell(thread, "turn/completed", turn);
    });
    hears(thread, "Thanks", || {});
    let voice = json!({ "role": "assistant", "text": "Any time." });
    tell(thread, "thread/realtime/transcript/done", voice);
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments != ["app-server"] {
        println!("{}", arguments.join(" "));
        return;
    }
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(asked) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let (method, params) = (asked["method"].as_str().unwrap_or(""), &asked["params"]);
        let result = match method {
            "account/read" => json!({ "account": { "type": "chatgpt" } }),
            "thread/realtime/listVoices" => json!({ "voices": { "v3": ["cove"] } }),
            _ => json!({}),
        };
        say(&json!({ "id": asked["id"], "result": result }));
        let thread = &params["threadId"];
        match method {
            "thread/realtime/start" => called(thread, &params["transport"]["sdp"]),
            "thread/realtime/stop" => {
                let why = json!({ "reason": "requested" });
                tell(thread, "thread/realtime/closed", why);
            }
            _ => {}
        }
    }
}
