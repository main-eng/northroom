use super::*;

const OFFER: &str = "v=0 the person's";
const ANSWER: &str = "v=0 the maker's";

/// What Codex is asked to do in `does`, by method.
fn told(does: &[Does]) -> Vec<&str> {
    does.iter()
        .filter_map(|does| match does {
            Does::Tell(message) => message["method"].as_str(),
            _ => None,
        })
        .collect()
}

/// The number of the request in `does` that asks for `method`.
fn number(does: &[Does], method: &str) -> String {
    let asked = does.iter().find_map(|does| match does {
        Does::Tell(message) if message["method"] == method => message["id"].as_str(),
        _ => None,
    });
    asked.expect("asked").to_owned()
}

fn note(voice: Value) -> Does {
    Does::Note(json!({ "voice": voice }))
}

fn says(method: &str, mut params: Value) -> Value {
    params["threadId"] = json!("t-1");
    json!({ "method": method, "params": params })
}

/// A voice whose Codex answers that the account is a `kind` one and has `voices`, with what that
/// came to.
fn voice(kind: &str, voices: Value) -> (Voice, Vec<Does>) {
    let mut voice = Voice::default();
    let asks = voice.opened("t-1");
    let account = json!({ "id": number(&asks, "account/read"),
        "result": { "account": { "type": kind } } });
    let voices = json!({ "id": number(&asks, "thread/realtime/listVoices"),
        "result": { "voices": voices } });
    // As they came once (0.180.0): the second first.
    assert_eq!(voice.heard(&voices, false), []);
    let does = voice.heard(&account, false);
    (voice, does)
}

/// One that is offered, with the call `c-1` on.
fn on_a_call() -> Voice {
    let (mut voice, _) = voice("chatgpt", json!({ "v3": ["cove"] }));
    assert_eq!(told(&voice.call("c-1", OFFER)), ["thread/realtime/start"]);
    let on = voice.heard(
        &says("thread/realtime/sdp", json!({ "sdp": ANSWER })),
        false,
    );
    assert_eq!(on, [note(json!({ "call": "c-1", "answer": ANSWER }))]);
    voice
}

#[test]
fn a_voice_is_offered_to_a_chatgpt_account_whose_codex_has_one() {
    let offered = [note(json!({ "offers": true }))];
    assert_eq!(voice("chatgpt", json!({ "v3": ["cove"] })).1, offered);
    // One signed in with a key, and a Codex with no such voices, or that knows of none.
    assert_eq!(voice("apiKey", json!({ "v3": ["cove"] })).1, []);
    assert_eq!(voice("chatgpt", json!({ "v3": [], "v4": ["cove"] })).1, []);
    assert_eq!(voice("chatgpt", Value::Null).1, []);

    // Signed out, it is offered no more.
    let (mut voice, _) = voice("chatgpt", json!({ "v3": ["cove"] }));
    let changed = json!({ "method": "account/updated", "params": {} });
    let asks = voice.heard(&changed, false);
    let account = json!({ "id": number(&asks, "account/read"), "result": { "account": null } });
    let voices = json!({ "id": number(&asks, "thread/realtime/listVoices"),
        "result": { "voices": { "v3": ["cove"] } } });
    assert_eq!(
        voice.heard(&account, false),
        [note(json!({ "offers": false }))]
    );
    assert_eq!(voice.heard(&voices, false), []);
    let refused = voice.call("c-1", OFFER);
    assert!(matches!(&refused[..], [Does::Note(over)] if over["voice"]["over"] != ""));
}

#[test]
fn what_is_asked_aloud_is_written_once_before_the_agent_begins_on_it() {
    let mut voice = on_a_call();
    let words = "How many files are here?";
    let begins = |role: &str| {
        let item = json!({ "type": "transcriptSegment", "role": role, "text": "" });
        says("thread/realtime/item/started", json!({ "item": item }))
    };
    let done = |role: &str, text: &str| {
        let said = json!({ "role": role, "text": text });
        says("thread/realtime/transcript/done", said)
    };
    let hands = json!({ "item": { "type": "handoff_request", "input_transcript": words } });
    let turn = |method: &str| says(method, json!({ "turn": { "id": "turn-1" } }));

    assert_eq!(voice.heard(&begins("user"), false), []);
    let hands = says("thread/realtime/itemAdded", hands);
    assert_eq!(voice.heard(&hands, false), [note(json!({ "you": words }))]);
    assert_eq!(voice.heard(&turn("turn/started"), false), [Does::Works]);
    assert_eq!(
        voice.heard(&done("user", " How many files are here?"), false),
        []
    );
    // The agent writes what the voice says of its work.
    assert_eq!(voice.heard(&done("assistant", " I'll look."), false), []);
    assert_eq!(voice.heard(&turn("turn/completed"), false), [Does::Rests]);
    assert_eq!(
        voice.heard(&done("assistant", " There are three."), false),
        []
    );

    // What the voice answers by itself is written nowhere else.
    assert_eq!(voice.heard(&begins("user"), false), []);
    assert_eq!(
        voice.heard(&done("user", " Thanks."), false),
        [note(json!({ "you": "Thanks." }))]
    );
    assert_eq!(
        voice.heard(&done("assistant", " Any time."), false),
        [note(json!({ "said": "Any time." }))]
    );
}

#[test]
fn a_turn_the_person_typed_is_no_call_s() {
    let mut voice = on_a_call();
    let turn = |method: &str| says(method, json!({ "turn": { "id": "turn-1" } }));
    assert_eq!(voice.heard(&turn("turn/started"), true), []);
    assert_eq!(voice.interrupt(), None);
    assert_eq!(voice.heard(&turn("turn/completed"), true), []);
    // Nor is one of another conversation, as an agent that this one started has.
    let mut other = turn("turn/started");
    other["params"]["threadId"] = json!("t-2");
    assert_eq!(voice.heard(&other, false), []);
}

#[test]
fn what_was_asked_aloud_goes_on_after_the_call_and_can_be_stopped() {
    let mut voice = on_a_call();
    let turn = |method: &str| says(method, json!({ "turn": { "id": "turn-1" } }));
    assert_eq!(voice.heard(&turn("turn/started"), false), [Does::Works]);
    let ends = voice.hang_up("c-1");
    assert_eq!(told(&ends), ["thread/realtime/stop"]);
    assert_eq!(
        ends.last(),
        Some(&note(json!({ "call": "c-1", "over": "" })))
    );
    let stops: Vec<Does> = voice.interrupt().into_iter().collect();
    assert_eq!(told(&stops), ["turn/interrupt"]);
    assert_eq!(voice.heard(&turn("turn/completed"), false), [Does::Rests]);
    assert_eq!(voice.interrupt(), None);
}

#[test]
fn the_next_call_begins_once_the_one_before_it_closed() {
    // What says that a call closed does not say which: begun at once, the new one was taken for
    // the one that closed.
    let mut voice = on_a_call();
    let closed = says("thread/realtime/closed", json!({ "reason": "requested" }));
    let ends = voice.call("c-2", OFFER);
    assert_eq!(told(&ends), ["thread/realtime/stop"]);
    assert_eq!(
        ends.last(),
        Some(&note(json!({ "call": "c-1", "over": "" })))
    );
    assert_eq!(
        told(&voice.heard(&closed, false)),
        ["thread/realtime/start"]
    );
    assert_eq!(told(&voice.hang_up("c-2")), ["thread/realtime/stop"]);
    assert_eq!(told(&voice.call("c-3", OFFER)), [] as [&str; 0]);
    assert_eq!(
        told(&voice.heard(&closed, false)),
        ["thread/realtime/start"]
    );
    // The other side ends that one.
    assert_eq!(
        voice.heard(&closed, false),
        [note(json!({ "call": "c-3", "over": "" }))]
    );
    // Hung up late, it stays as it was.
    assert_eq!(voice.hang_up("c-3"), []);
}

#[test]
fn a_call_that_fails_says_why_in_words() {
    let mut voice = on_a_call();
    let why = r#"{"error":{"message":"Voice is not in this plan.","code":"no"}}"#;
    let failed = voice.heard(
        &says("thread/realtime/error", json!({ "message": why })),
        false,
    );
    let over = json!({ "call": "c-1", "over": "Voice is not in this plan." });
    assert_eq!(failed.last(), Some(&note(over)));

    // Refused as it is asked for.
    let (mut voice, _) = self::voice("chatgpt", json!({ "v3": ["cove"] }));
    let asked = number(&voice.call("c-1", OFFER), "thread/realtime/start");
    let refused = json!({ "id": asked, "error": { "code": -32600, "message": "Not now." } });
    let over = json!({ "call": "c-1", "over": "Not now." });
    assert_eq!(voice.heard(&refused, false), [note(over)]);
}

#[test]
fn a_call_ends_with_its_conversation_and_with_codex() {
    let mut voice = on_a_call();
    let over = note(json!({ "call": "c-1", "over": "" }));
    let opens = voice.opened("t-2");
    assert!(opens.contains(&over) && told(&opens).contains(&"thread/realtime/stop"));
    // Codex says that it closed of the conversation left, and the next one has its own calls.
    let closed = says("thread/realtime/closed", json!({ "reason": "requested" }));
    assert_eq!(voice.heard(&closed, false), []);
    assert_eq!(told(&voice.call("c-2", OFFER)), ["thread/realtime/start"]);

    let mut voice = on_a_call();
    let turn = says("turn/started", json!({ "turn": { "id": "turn-1" } }));
    voice.heard(&turn, false);
    let gone = voice.gone();
    let offers = note(json!({ "offers": false }));
    assert_eq!(gone, [over, offers, Does::Rests]);
}
