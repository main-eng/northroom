use super::*;

/// The message of the only thing to do, which is to send it.
fn sent(outs: &[Out]) -> &Value {
    match outs {
        [Out::Send(message)] => message,
        other => panic!("not one message sent: {other:?}"),
    }
}

fn reports(outs: &[Out]) -> Vec<&str> {
    outs.iter()
        .filter_map(|out| match out {
            Out::Report(report) => Some(report.as_str()),
            _ => None,
        })
        .collect()
}

fn answer(to: &Value, result: Value) -> Value {
    wire::result(&to["id"], result)
}

fn refuse(to: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": to["id"], "error": { "code": code, "message": message } })
}

fn update(update: Value) -> Value {
    update_of("theirs", update)
}

/// An update of the session `session`'s: a conversation's, or that of an agent it started.
fn update_of(session: &str, update: Value) -> Value {
    wire::notice(
        "session/update",
        json!({ "sessionId": session, "update": update }),
    )
}

fn words(text: &str) -> Vec<Value> {
    vec![json!({ "type": "text", "text": text })]
}

/// A conversation opened anew with an agent that takes pictures.
fn open() -> Client {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let can = json!({ "protocolVersion": 1, "agentCapabilities": {
        "promptCapabilities": { "image": true },
    } });
    let new = client.heard(&answer(sent(&first), can));
    assert_eq!(sent(&new)["method"], "session/new");
    assert_eq!(sent(&new)["params"]["cwd"], "/work");
    let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    assert_eq!(reports(&outs), ["activity=idle"]);
    client
}

#[test]
fn a_conversation_begins_with_what_the_bridge_is_and_opens_anew() {
    let (client, first) = Client::begin("/work", None, StartsWith::default());
    let hello = sent(&first);
    assert_eq!(hello["method"], "initialize");
    assert_eq!(hello["params"]["protocolVersion"], 1);
    // None of the protocol's services that act for the agent is offered: only questions,
    // as a form, a page to send the person to, the agents it starts shown each in a session
    // of its own, what it would send only to an app that shows it, the places a conversation
    // goes back to, and a sign-in that is the agent's own program to run, which Claude's
    // adapter lists its ways of to no app that does not say it runs one.
    assert_eq!(
        hello["params"]["clientCapabilities"],
        json!({
            "auth": { "terminal": true },
            "elicitation": { "form": {}, "url": {} },
            "subagents": {},
            "plan": {},
            "session": {
                "notices": {},
                "compaction": {},
                "configOptions": { "boolean": {} },
                "cursors": {},
                "rewind": {},
            },
        })
    );
    assert!(!client.takes_pictures());
    assert!(open().takes_pictures());
}

#[test]
fn what_is_said_is_given_to_the_agent_and_its_turn_reported() {
    let mut client = open();
    let outs = client.say(words("Sort the receipts"));
    let [Out::Keep(kept), Out::Deliver(prompt), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(kept["id"], prompt["id"]);
    assert_eq!(prompt["method"], "session/prompt");
    assert_eq!(prompt["params"]["sessionId"], "theirs");
    assert_eq!(prompt["params"]["prompt"][0]["text"], "Sort the receipts");
    assert_eq!(working, "activity=working");

    let chunk = |text: &str| {
        update(json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": text } }))
    };
    assert!(client.heard(&chunk("Looking")).is_empty());
    client.heard(&update(
        json!({ "sessionUpdate": "tool_call", "toolCallId": "t1",
        "title": "Read receipts.csv" }),
    ));
    client.heard(&chunk("Sorted by \"month\".\n"));
    client.heard(&chunk("Done."));
    let outs = client.heard(&answer(prompt, json!({ "stopReason": "end_turn" })));
    // Only what it said after its last step, as one report without a line's end in it.
    assert_eq!(
        reports(&outs),
        [r#"said=Sorted by \"month\".\nDone."#, "activity=finished"]
    );
}

#[test]
fn a_picture_said_before_the_agent_tells_it_takes_them_is_given_as_one() {
    let folder = tempfile::tempdir().expect("folder");
    let picture = folder.path().join("a shot.png");
    std::fs::write(&picture, b"foo").expect("picture");
    let files = [picture.to_string_lossy().into_owned()];
    for (takes, kind) in [(true, "image"), (false, "resource_link")] {
        let (mut client, first) = Client::begin("/work", None, StartsWith::default());
        client.say(attach::blocks("", &files, client.takes_pictures()));
        let can = json!({ "agentCapabilities": { "promptCapabilities": { "image": takes } } });
        let new = client.heard(&answer(sent(&first), can));
        let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
        let [Out::Report(_), Out::Deliver(prompt), Out::Report(_)] = outs.as_slice() else {
            panic!("{outs:?}");
        };
        assert_eq!(prompt["params"]["prompt"][0]["type"], kind);
    }
}

#[test]
fn what_is_said_before_the_agent_can_take_it_waits_its_turn() {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    // Said while the agent still starts: kept in the log now, given once it is open.
    let outs = client.say(words("First"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]));
    let new = client.heard(&answer(sent(&first), json!({})));
    let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let [Out::Report(_), Out::Deliver(first_prompt), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(first_prompt["params"]["sessionId"], "theirs");

    // Said while it answers: given when the turn ends.
    let outs = client.say(words("Second"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]));
    let outs = client.heard(&answer(first_prompt, json!({ "stopReason": "end_turn" })));
    let [Out::Report(finished), Out::Deliver(second), Out::Report(working)] = outs.as_slice()
    else {
        panic!("{outs:?}");
    };
    assert_eq!(
        (finished.as_str(), working.as_str()),
        ("activity=finished", "activity=working")
    );
    assert_eq!(second["params"]["prompt"][0]["text"], "Second");
}

/// A conversation opened anew with an agent that takes what is said in the middle of its turn,
/// as Claude's and Codex's adapters say they do, with a turn begun.
fn open_steering() -> (Client, Value) {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let can = json!({ "protocolVersion": 1, "agentCapabilities": {},
        "_meta": { "steering": { "supported": true } } });
    let new = client.heard(&answer(sent(&first), can));
    client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let outs = client.say(words("Sort the receipts"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    (client, prompt.clone())
}

#[test]
fn what_is_said_while_the_agent_works_goes_into_its_turn() {
    let (mut client, prompt) = open_steering();
    let outs = client.say(words("Use the 2020 folder"));
    // Sent now, and logged as sent: nothing waits for the turn to end.
    let steer = sent(&outs);
    assert_eq!(steer["method"], STEER);
    assert_eq!(steer["params"]["sessionId"], "theirs");
    assert_eq!(steer["params"]["prompt"][0]["text"], "Use the 2020 folder");
    // Should the turn end first, the agent leaves the words to the bridge.
    assert_eq!(
        steer["params"]["_meta"]["steering"]["idleBehavior"],
        "promptRequired"
    );
    assert!(client
        .heard(&answer(steer, json!({ "outcome": "injected" })))
        .is_empty());
    // The turn ends once; nothing said is given again.
    let outs = client.heard(&answer(&prompt, json!({ "stopReason": "end_turn" })));
    assert_eq!(reports(&outs), ["activity=finished"]);
    assert!(!outs.iter().any(|out| matches!(out, Out::Deliver(_))));
}

#[test]
fn what_the_agent_did_not_take_into_its_turn_is_a_turn_of_its_own_first() {
    let (mut client, prompt) = open_steering();
    let outs = client.say(words("Use the 2020 folder"));
    let steer = sent(&outs).clone();
    // The turn ended as the words went; what is said after them waits behind them.
    let outs = client.heard(&answer(&prompt, json!({ "stopReason": "end_turn" })));
    assert_eq!(reports(&outs), ["activity=finished"]);
    let outs = client.say(words("And 2021"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]));
    let outs = client.heard(&answer(
        &steer,
        json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }),
    ));
    // Not logged again: the log holds them as said, where they were said.
    let [Out::Deliver(first), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(first["method"], "session/prompt");
    assert_eq!(first["params"]["sessionId"], "theirs");
    assert_eq!(first["params"]["prompt"][0]["text"], "Use the 2020 folder");
    assert_eq!(working, "activity=working");
    let outs = client.heard(&answer(first, json!({ "stopReason": "end_turn" })));
    let Some(Out::Deliver(second)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    assert_eq!(second["params"]["prompt"][0]["text"], "And 2021");
}

#[test]
fn what_an_agent_refuses_to_take_into_its_turn_waits_for_the_turn_to_end() {
    let (mut client, prompt) = open_steering();
    let outs = client.say(words("Use the 2020 folder"));
    let steer = sent(&outs).clone();
    assert!(client
        .heard(&refuse(&steer, -32602, "unsupported prompt content"))
        .is_empty());
    let outs = client.heard(&answer(&prompt, json!({ "stopReason": "end_turn" })));
    let [Out::Report(finished), Out::Deliver(again), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(finished, "activity=finished");
    assert_eq!(again["params"]["prompt"][0]["text"], "Use the 2020 folder");
}

/// The agent names the place `place`, which it can go back to when `goes_back`.
fn place(place: &str, goes_back: bool) -> Value {
    let mut can = json!({ "fork": {} });
    if goes_back {
        can["rewind"] = json!({});
    }
    update(
        json!({ "sessionUpdate": "cursor_update", "cursorId": place, "capabilities": can,
        "anchor": { "type": "user_message", "messageId": "m", "position": "before" } }),
    )
}

fn notes(outs: &[Out]) -> Vec<&Value> {
    outs.iter()
        .filter_map(|out| match out {
            Out::Note(note) => Some(note),
            _ => None,
        })
        .collect()
}

#[test]
fn a_place_the_agent_can_go_back_to_is_noted_with_what_was_said_there() {
    let mut client = open();
    // Between turns a place is before nothing the person said.
    assert!(client.heard(&place("before:m1", true)).is_empty());
    let outs = client.say(words("Sort the receipts"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    // One it can only branch from is not one to go back to.
    assert!(client.heard(&place("after:m1", false)).is_empty());
    let outs = client.heard(&place("before:m2", true));
    assert_eq!(
        notes(&outs),
        [&json!({ "back": { "to": "before:m2", "said": prompt["id"] } })]
    );
}

#[test]
fn a_place_before_what_was_said_into_a_turn_is_noted_with_the_request_the_log_holds() {
    let (mut client, prompt) = open_steering();
    let steer = sent(&client.say(words("Use the 2020 folder"))).clone();
    client.heard(&answer(&prompt, json!({ "stopReason": "end_turn" })));
    // Not taken into the turn, it is a turn of its own by a request the log does not hold.
    let outs = client.heard(&answer(&steer, json!({ "outcome": "promptRequired" })));
    let Some(Out::Deliver(turn)) = outs.first() else {
        panic!("{outs:?}");
    };
    assert_ne!(turn["id"], steer["id"]);
    let outs = client.heard(&place("before:m2", true));
    assert_eq!(
        notes(&outs),
        [&json!({ "back": { "to": "before:m2", "said": steer["id"] } })]
    );
    // The next turn is noted by its own request again.
    client.heard(&answer(turn, json!({ "stopReason": "end_turn" })));
    let outs = client.say(words("And 2021"));
    let Some(Out::Deliver(next)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&place("before:m3", true));
    assert_eq!(
        notes(&outs),
        [&json!({ "back": { "to": "before:m3", "said": next["id"] } })]
    );
}

#[test]
fn going_back_is_asked_between_turns_and_what_is_said_meanwhile_waits_for_it() {
    let mut client = open();
    let outs = client.say(words("Sort the receipts"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    let back = Order::Back("before:m2".to_owned());
    // Not in a turn.
    assert!(client.told(&back).is_empty());
    client.heard(&answer(prompt, json!({ "stopReason": "end_turn" })));
    let outs = client.told(&back);
    let asked = sent(&outs).clone();
    assert_eq!(asked["method"], "session/rewind");
    assert_eq!(
        asked["params"],
        json!({ "sessionId": "theirs", "cursorId": "before:m2" })
    );
    // Not twice at once.
    assert!(client.told(&back).is_empty());
    // What the person says now is said from where the agent went back to.
    let outs = client.say(words("Sort them by year"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]));
    let outs = client.heard(&answer(&asked, json!({})));
    let [Out::Deliver(again), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(again["params"]["prompt"][0]["text"], "Sort them by year");
    assert_eq!(working, "activity=working");
}

#[test]
fn an_agent_that_does_not_go_back_says_why_and_the_conversation_goes_on() {
    let mut client = open();
    let asked = sent(&client.told(&Order::Back("before:m2".to_owned()))).clone();
    let outs = client.say(words("Sort them by year"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]));
    let why = "Session theirs was not rewound: a background task is running.";
    let outs = client.heard(&refuse(&asked, -32603, why));
    let [Out::Note(note), Out::Deliver(said), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note["error"]["text"], why);
    assert_eq!(said["params"]["prompt"][0]["text"], "Sort them by year");
    // It can be asked again.
    client.heard(&answer(said, json!({ "stopReason": "end_turn" })));
    assert_eq!(
        sent(&client.told(&Order::Back("before:m2".to_owned())))["method"],
        "session/rewind"
    );
}

#[test]
fn the_agent_asks_for_leave_and_is_given_the_choice_picked() {
    let mut client = open();
    client.say(words("Delete the old ones"));
    let asks = wire::request(
        41,
        "session/request_permission",
        json!({
            "sessionId": "theirs",
            "toolCall": { "toolCallId": "t1", "title": "rm old/*; echo done" },
            "options": [{ "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" }],
        }),
    );
    assert!(client.keeps(&asks));
    let outs = client.heard(&asks);
    assert_eq!(
        reports(&outs),
        ["allow=rm old/*, echo done;", "activity=needs-you"]
    );

    // An answer to something it did not ask is passed over.
    let other = Order::Answer {
        request: json!(40),
        option: None,
    };
    assert!(client.told(&other).is_empty());
    let picked = Order::Answer {
        request: json!(41),
        option: Some("allow-once".to_owned()),
    };
    let outs = client.told(&picked);
    let [Out::Send(given), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(given["id"], 41);
    assert_eq!(
        given["result"]["outcome"],
        json!({ "outcome": "selected", "optionId": "allow-once" })
    );
    assert_eq!(working, "activity=working");
    // Answered once.
    assert!(client.told(&picked).is_empty());
}

/// Questions as an agent asks them: a form, by the name of each answer's field.
fn questions(id: u64) -> Value {
    wire::request(
        id,
        "elicitation/create",
        json!({
            "sessionId": "theirs",
            "toolCallId": "t2",
            "mode": "form",
            "message": "Which colour; and why?",
            "requestedSchema": { "type": "object", "properties": {
                "question_0": { "type": "string", "oneOf": [{ "const": "Blue", "title": "Blue" }] },
            } },
        }),
    )
}

#[test]
fn the_agent_asks_questions_and_is_given_the_answers() {
    let mut client = open();
    client.say(words("Paint it"));
    let outs = client.heard(&questions(51));
    assert_eq!(
        reports(&outs),
        ["question=Which colour, and why?", "activity=needs-you"]
    );
    // A choice is no answer to questions, and answers are none to a request for leave.
    let choice = Order::Answer {
        request: json!(51),
        option: Some("Blue".to_owned()),
    };
    assert!(client.told(&choice).is_empty());
    let answers = Order::Reply {
        request: json!(51),
        content: Some(json!({ "question_0": "Blue" })),
    };
    let outs = client.told(&answers);
    let [Out::Send(given), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(given["id"], 51);
    assert_eq!(
        given["result"],
        json!({ "action": "accept", "content": { "question_0": "Blue" } })
    );
    assert_eq!(working, "activity=working");
    assert!(client.told(&answers).is_empty());

    // Answered with nothing, the agent is told the person declined.
    client.heard(&questions(52));
    let none = Order::Reply {
        request: json!(52),
        content: None,
    };
    let outs = client.told(&none);
    assert_eq!(sent(&outs[..1])["result"], json!({ "action": "decline" }));

    // Stopped, they are answered as not answered.
    client.heard(&questions(53));
    let outs = client.told(&Order::Stop);
    let [Out::Send(_), Out::Send(unanswered)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(unanswered["result"], json!({ "action": "cancel" }));
}

/// The agent sends the person to the page at `url`, in its conversation.
fn sends_to(id: u64, url: &str) -> Value {
    wire::request(
        id,
        "elicitation/create",
        json!({ "sessionId": "theirs", "mode": "url", "url": url, "elicitationId": "e1",
            "message": "Authenticate with MCP server mail" }),
    )
}

#[test]
fn a_page_the_agent_sends_the_person_to_is_shown_and_it_is_told_whether_they_went() {
    let mut client = open();
    client.say(words("Read my mail"));
    for (id, option, action) in [
        (61, Some(WENT), "accept"),
        (62, Some(WILL_NOT_GO), "decline"),
        (63, None, "cancel"),
    ] {
        let outs = client.heard(&sends_to(id, "https://mail.example/sign-in"));
        let [Out::Note(note), Out::Report(asks), Out::Report(needs)] = outs.as_slice() else {
            panic!("{outs:?}");
        };
        assert_eq!(
            note,
            &json!({ "page": { "url": "https://mail.example/sign-in",
                "about": "Authenticate with MCP server mail" } })
        );
        assert_eq!(asks, "question=Authenticate with MCP server mail");
        assert_eq!(needs, "activity=needs-you");
        let picked = Order::Answer {
            request: json!(id),
            option: option.map(str::to_owned),
        };
        let outs = client.told(&picked);
        assert_eq!(sent(&outs[..1])["result"], json!({ "action": action }));
        assert!(client.told(&picked).is_empty(), "answered once");
    }
    // The person may stop it, and is sent to no page but the web's.
    client.heard(&sends_to(64, "https://mail.example"));
    let outs = client.told(&Order::Stop);
    let [Out::Send(_), Out::Send(unanswered)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(unanswered["result"], json!({ "action": "cancel" }));
    for other in [
        "http://mail.example",
        "file:///etc/passwd",
        "https://a.example/ b",
    ] {
        let outs = client.heard(&sends_to(65, other));
        assert_eq!(sent(&outs)["error"]["code"], -32602, "{other}");
    }
}

/// A tool's server asks for a sign-in once the turn that wanted it is over (`/mcp reconnect` in
/// Claude). The session went on needing the person until their next words, and the phone takes
/// none while it does (2026-12-31, found in review).
#[test]
fn a_page_asked_for_between_turns_needs_the_person_no_longer_than_it_is_asked() {
    let mut client = open();
    client.heard(&sends_to(61, "https://mail.example/sign-in"));
    let went = Order::Answer {
        request: json!(61),
        option: Some(WENT.to_owned()),
    };
    assert_eq!(reports(&client.told(&went)), ["activity=idle"]);
    client.heard(&sends_to(62, "https://mail.example/sign-in"));
    let taken_back = wire::notice(WITHDRAWN, json!({ "requestId": 62 }));
    assert_eq!(reports(&client.heard(&taken_back)), ["activity=finished"]);
}

#[test]
fn what_the_agent_calls_the_conversation_names_the_session() {
    let mut client = open();
    let named = update(json!({ "sessionUpdate": "session_info_update",
        "title": " Sorting the\u{7} receipts ", "updatedAt": "2026-12-10T23:08:49.121Z" }));
    assert_eq!(
        client.heard(&named),
        [Out::Title("Sorting the\u{7} receipts".to_owned())]
    );
    // One that says no title names nothing.
    let dated = update(json!({ "sessionUpdate": "session_info_update",
        "updatedAt": "2026-12-10T23:08:49.121Z" }));
    assert!(client.heard(&dated).is_empty());
}

#[test]
fn the_app_s_own_tools_are_given_and_need_no_leave() {
    let (mut client, _) = open_with_earlier();
    let server = json!({ "name": "northroom", "command": "/app/bridge", "args": [], "env": [] });
    client.serve(server.clone());
    let outs = client.told(&Order::Fresh);
    let [Out::Note(_), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(new["params"]["mcpServers"], json!([server]));

    let mut client = open();
    client.say(words("A timer"));
    let asks = |name: &str, source: &str| {
        let of = json!({ "toolName": "mcp__northroom__pin_widget",
            "mcpServer": { "name": name, "source": source } });
        wire::request(
            41,
            "session/request_permission",
            json!({
                "sessionId": "theirs",
                "toolCall": { "toolCallId": "t1", "_meta": { "claudeCode": of } },
                "options": [
                    { "optionId": "always", "name": "Always", "kind": "allow_always" },
                    { "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" },
                ],
            }),
        )
    };
    // The person is not asked, nor told that they are, and the log does not say so.
    let ours = asks("northroom", "dynamic");
    assert!(!client.keeps(&ours));
    let outs = client.heard(&ours);
    let [Out::Deliver(given)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(given["id"], 41);
    assert_eq!(given["result"]["outcome"]["optionId"], "allow-once");
    // A server of the person's own is asked about, whatever it is called.
    for theirs in [asks("northroom", "user"), asks("other", "dynamic")] {
        assert!(client.keeps(&theirs));
        let outs = client.heard(&theirs);
        assert!(reports(&outs).contains(&"activity=needs-you"), "{outs:?}");
    }
}

#[test]
fn stopping_tells_the_agent_and_answers_what_it_asked_with_no_choice() {
    let mut client = open();
    // Nothing to stop.
    assert!(client.told(&Order::Stop).is_empty());
    client.say(words("Go"));
    client.heard(&wire::request(7, "session/request_permission", json!({})));
    let outs = client.told(&Order::Stop);
    let [Out::Send(cancel), Out::Send(unanswered)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "theirs");
    assert!(cancel.get("id").is_none());
    assert_eq!(unanswered["id"], 7);
    assert_eq!(unanswered["result"]["outcome"]["outcome"], "cancelled");
}

#[test]
fn an_option_and_a_mode_are_changed_in_the_open_conversation() {
    let mut client = open();
    let set = Order::Set {
        option: "model".to_owned(),
        value: json!("opus"),
    };
    let outs = client.told(&set);
    let asked = sent(&outs);
    assert_eq!(asked["method"], "session/set_config_option");
    assert_eq!(
        asked["params"],
        json!({ "sessionId": "theirs", "configId": "model", "value": "opus" })
    );
    // The agent refusing it is noted, and nothing else comes of it.
    let outs = client.heard(&refuse(asked, -32602, "No such model"));
    assert_eq!(
        outs,
        [Out::Note(
            json!({ "error": { "text": "No such model", "code": -32602 } })
        )]
    );
    let outs = client.told(&Order::Mode("plan".to_owned()));
    assert_eq!(sent(&outs)["method"], "session/set_mode");
    assert_eq!(sent(&outs)["params"]["modeId"], "plan");
    // An option turned on or off is set as the protocol names one.
    let outs = client.told(&Order::Set {
        option: "fast".to_owned(),
        value: json!(true),
    });
    assert_eq!(
        sent(&outs)["params"],
        json!({ "sessionId": "theirs", "configId": "fast", "type": "boolean", "value": true })
    );
}

#[test]
fn what_the_bridge_does_not_offer_is_refused() {
    let mut client = open();
    let asked = wire::request(3, "fs/read_text_file", json!({ "path": "/etc/hosts" }));
    let outs = client.heard(&asked);
    assert_eq!(sent(&outs)["error"]["code"], -32601);
    assert_eq!(sent(&outs)["id"], 3);
}

#[test]
fn a_conversation_is_taken_up_again_the_way_the_agent_can() {
    let taken_up = |can: Value| {
        let (mut client, first) =
            Client::begin("/work", Some("theirs".to_owned()), StartsWith::default());
        let outs = client.heard(&answer(sent(&first), json!({ "agentCapabilities": can })));
        (client, outs)
    };
    // Resumed, with nothing said again.
    let (mut client, outs) = taken_up(json!({ "sessionCapabilities": { "resume": {} } }));
    assert_eq!(sent(&outs)["method"], "session/resume");
    assert_eq!(sent(&outs)["params"]["sessionId"], "theirs");
    client.heard(&answer(sent(&outs), json!({})));
    let outs = client.say(words("Go on"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    assert_eq!(prompt["params"]["sessionId"], "theirs");

    // Loaded: what the agent says again is left out of the log, until it has loaded.
    let (mut client, outs) = taken_up(json!({ "loadSession": true }));
    assert_eq!(sent(&outs)["method"], "session/load");
    let again = update(json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": "Before." } }));
    assert!(!client.keeps(&again));
    for kind in [
        "available_commands_update",
        "current_mode_update",
        "config_option_update",
    ] {
        assert!(client.keeps(&update(json!({"sessionUpdate": kind}))));
    }
    client.heard(&again);
    client.heard(&answer(sent(&outs), json!(null)));
    assert!(client.keeps(&again));

    // An agent that can do neither begins another, and so does one that fails to.
    let (_, outs) = taken_up(json!({}));
    assert_eq!(outs[0], Out::Note(json!({ "anew": true })));
    let (mut client, outs) = taken_up(json!({ "loadSession": true }));
    let outs = client.heard(&refuse(sent(&outs), -32002, "No such session"));
    let [Out::Note(note), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "anew": true }));
    assert_eq!(new["method"], "session/new");
    assert!(new["params"].get("sessionId").is_none());
}

#[test]
fn the_commands_an_agent_says_it_takes_are_kept_for_the_next() {
    let (mut client, _) = begin_with_options();
    let commands = json!([{ "name": "review", "description": "Review" }]);
    let said = |update_of: Value| update(update_of);
    let outs = client.heard(&said(json!({
        "sessionUpdate": "available_commands_update", "availableCommands": commands })));
    assert_eq!(outs, [Out::Commands(commands)]);
    let nothing = said(json!({ "sessionUpdate": "available_commands_update" }));
    assert_eq!(client.heard(&nothing), []);
}

#[test]
fn a_missing_session_id_never_leaves_an_idle_conversation_that_cannot_receive_prompts() {
    for missing in [
        json!({}),
        json!({"sessionId":""}),
        json!({"sessionId":"  "}),
    ] {
        let (mut client, first) = Client::begin("/work", None, StartsWith::default());
        let new = client.heard(&answer(sent(&first), json!({})));
        let outs = client.heard(&answer(sent(&new), missing.clone()));
        assert!(matches!(outs.as_slice(), [Out::Note(_)]));
        assert!(client.failed());

        let mut client = open();
        let fresh = client.told(&Order::Fresh);
        let [Out::Note(_), Out::Send(new)] = fresh.as_slice() else {
            panic!("{fresh:?}")
        };
        let outs = client.heard(&answer(new, missing));
        assert!(matches!(outs.as_slice(), [Out::Note(_)]));
        assert!(!client.failed());
        let turn = client.say(words("Continue"));
        assert!(
            matches!(&turn[1], Out::Deliver(prompt) if prompt["params"]["sessionId"] == "theirs")
        );
    }
}

#[test]
fn a_conversation_that_can_t_be_opened_has_failed() {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let new = client.heard(&answer(sent(&first), json!({})));
    let outs = client.heard(&refuse(sent(&new), -32000, "Authentication required"));
    assert_eq!(
        outs,
        [Out::Note(
            json!({ "error": { "text": "Authentication required. Sign in with the agent's own program in a terminal, then reopen the session.", "code": -32000 } })
        )]
    );
    assert!(client.failed());
    assert!(client.say(words("Hello")).is_empty());
}

#[test]
fn a_turn_the_agent_fails_is_noted_and_ended() {
    let mut client = open();
    let outs = client.say(words("Go"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&refuse(prompt, -32603, "Overloaded"));
    assert!(matches!(outs.first(), Some(Out::Note(_))));
    // It waits on the person, who has to try again: what failed is what it asks.
    assert_eq!(reports(&outs), ["activity=needs-you", "notice=Overloaded"]);
    assert!(!client.failed());
}

#[test]
fn a_turn_the_agent_s_rate_limit_ended_waits_on_the_person_and_says_why() {
    let mut client = open();
    let outs = client.say(words("Go"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    // As Claude's adapter ends a turn its plan's limit stopped (`quotaStatus.exceededError`).
    let limited = json!({ "jsonrpc": "2.0", "id": prompt["id"], "error": { "code": -32003,
        "message": "You've hit your limit · resets 5pm (America/Los_Angeles)",
        "data": { "errorKind": "rate_limit" } } });
    let outs = client.heard(&limited);
    assert_eq!(
        reports(&outs),
        [
            "activity=needs-you",
            "notice=You've hit your limit · resets 5pm (America/Los_Angeles)"
        ]
    );
    // What is said next is a turn of its own, at work again.
    let outs = client.say(words("Go on"));
    assert_eq!(reports(&outs), ["activity=working"]);
}

#[test]
fn a_turn_stopped_with_an_error_that_says_so_is_finished() {
    let mut client = open();
    let outs = client.say(words("Go"));
    let Some(Out::Deliver(prompt)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&refuse(prompt, -32800, "Request cancelled"));
    assert_eq!(reports(&outs), ["activity=finished"]);
}

#[test]
fn a_request_for_leave_the_agent_takes_back_is_no_longer_asked() {
    let mut client = open();
    client.say(words("Go"));
    client.heard(&wire::request(7, "session/request_permission", json!({})));
    let other = wire::notice(WITHDRAWN, json!({ "requestId": 8 }));
    assert!(client.heard(&other).is_empty());
    let outs = client.heard(&wire::notice(WITHDRAWN, json!({ "requestId": 7 })));
    assert_eq!(reports(&outs), ["activity=working"]);
    // Nothing is left to answer.
    let late = Order::Answer {
        request: json!(7),
        option: Some("yes".to_owned()),
    };
    assert!(client.told(&late).is_empty());
}

/// A conversation opened anew with an agent that lists its earlier conversations and says
/// one again when it is taken up, and the request for the list.
fn open_with_earlier() -> (Client, Value) {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let can = json!({ "protocolVersion": 1, "agentCapabilities": {
        "loadSession": true,
        "sessionCapabilities": { "list": {}, "resume": {} },
    } });
    let new = client.heard(&answer(sent(&first), can));
    let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let [Out::Report(_), Out::Send(list)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(list["method"], "session/list");
    assert_eq!(list["params"], json!({ "cwd": "/work" }));
    let list = list.clone();
    (client, list)
}

#[test]
fn an_earlier_conversation_is_taken_up_in_place_of_the_one_open() {
    let (mut client, list) = open_with_earlier();
    let listed = json!({ "sessions": [{ "sessionId": "earlier", "cwd": "/work" }] });
    assert_eq!(client.heard(&answer(&list, listed)), []);

    let outs = client.told(&Order::Earlier("earlier".to_owned()));
    let [Out::Note(note), Out::Send(load)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "earlier": { "session": "earlier" } }));
    // It is said again, for the person to read, when the agent can do that.
    assert_eq!(load["method"], "session/load");
    assert_eq!(
        load["params"],
        json!({ "sessionId": "earlier", "cwd": "/work", "mcpServers": [] })
    );
    // What the agent says again is kept, and what the person says meanwhile waits.
    let says = |text: &str| {
        let update = json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": text } });
        update_of("earlier", update)
    };
    let again = says("Said before.");
    assert!(client.keeps(&again));
    assert_eq!(client.heard(&again), []);
    let outs = client.say(words("And then?"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]), "{outs:?}");

    let outs = client.heard(&answer(load, json!({})));
    let [Out::Deliver(prompt), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(prompt["params"]["sessionId"], "earlier");
    // Its turn ends with what it said in it, not with what it said again.
    assert_eq!(client.heard(&says("Then this.")), []);
    let outs = client.heard(&answer(prompt, json!({ "stopReason": "end_turn" })));
    assert_eq!(reports(&outs), ["said=Then this.", "activity=finished"]);
}

#[test]
fn an_earlier_conversation_that_can_t_be_taken_up_leaves_the_one_open() {
    let (mut client, _) = open_with_earlier();
    let outs = client.told(&Order::Earlier("gone".to_owned()));
    let [Out::Note(_), Out::Send(load)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&refuse(load, -32002, "No such session"));
    let [Out::Note(note)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note["error"]["text"], "No such session");
    assert!(!client.failed());
    // What the agent says in the one it could not open is not of the one that is.
    let says_in = |session: &str| {
        let update = json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": "Built." } });
        update_of(session, update)
    };
    assert!(!client.keeps(&says_in("gone")));
    assert!(client.keeps(&says_in("theirs")));
    let outs = client.say(words("Still here?"));
    let [Out::Keep(_), Out::Deliver(prompt), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(prompt["params"]["sessionId"], "theirs");
}

#[test]
fn an_earlier_conversation_is_not_taken_up_in_a_turn_or_by_an_agent_that_can_t() {
    let (mut client, _) = open_with_earlier();
    client.say(words("Work"));
    assert_eq!(client.told(&Order::Earlier("earlier".to_owned())), []);
    // An agent that neither lists nor takes up conversations is asked for no list.
    let mut plain = open();
    assert_eq!(plain.told(&Order::Earlier("earlier".to_owned())), []);
}

#[test]
fn a_cleared_conversation_is_a_new_one_in_place_of_the_one_open() {
    let (mut client, _) = open_with_earlier();
    let outs = client.told(&Order::Fresh);
    let [Out::Note(note), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "fresh": true }));
    assert_eq!(new["method"], "session/new");
    assert_eq!(new["params"], json!({ "cwd": "/work", "mcpServers": [] }));
    // What the person says meanwhile waits for the new one, and is said in it.
    let outs = client.say(words("Start over"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]), "{outs:?}");
    let outs = client.heard(&answer(new, json!({ "sessionId": "fresh" })));
    let [Out::Deliver(prompt), Out::Report(_), Out::Send(list)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(prompt["params"]["sessionId"], "fresh");
    // The one left is among the earlier ones the agent lists now.
    assert_eq!(list["method"], "session/list");
}

#[test]
fn the_conversation_left_is_closed_by_an_agent_that_closes_one() {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let can = json!({ "protocolVersion": 1, "agentCapabilities": {
        "sessionCapabilities": { "close": {} },
    } });
    let new = client.heard(&answer(sent(&first), can));
    client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let outs = client.told(&Order::Fresh);
    let [Out::Note(_), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&answer(new, json!({ "sessionId": "fresh" })));
    let [Out::Send(close)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(close["method"], "session/close");
    assert_eq!(close["params"], json!({ "sessionId": "theirs" }));
    // One it could not close is nothing the person is told.
    assert_eq!(client.heard(&refuse(close, -32603, "Busy")), []);
    assert!(!client.failed());
}

#[test]
fn a_conversation_that_can_t_be_cleared_is_still_the_one_open() {
    let (mut client, _) = open_with_earlier();
    let outs = client.told(&Order::Fresh);
    let [Out::Note(_), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    // What was said meanwhile is said in the one still open.
    let outs = client.say(words("Still here?"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]), "{outs:?}");
    let outs = client.heard(&refuse(new, -32603, "No room"));
    let [Out::Deliver(prompt), Out::Report(_), Out::Note(note)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note["error"]["text"], "No room");
    assert!(!client.failed());
    assert_eq!(prompt["params"]["sessionId"], "theirs");
    // In a turn, nothing is cleared.
    assert_eq!(client.told(&Order::Fresh), []);
}

/// A conversation begun with an agent that has these ways of signing in, as far as its
/// first try to open, which the agent refuses for want of a sign-in.
fn not_signed_in(ways: Value, resumes: Option<&str>) -> (Client, Vec<Out>) {
    let (mut client, first) =
        Client::begin("/work", resumes.map(str::to_owned), StartsWith::default());
    let can = json!({ "protocolVersion": 1, "authMethods": ways,
        "agentCapabilities": { "loadSession": true } });
    let open = client.heard(&answer(sent(&first), can));
    let outs = client.heard(&refuse(sent(&open), -32000, "Authentication required"));
    (client, outs)
}

#[test]
fn an_agent_with_one_way_of_signing_in_is_signed_in_to_and_the_conversation_opened() {
    let grok = json!([{ "id": "grok.com", "name": "Grok", "description": "Sign in with Grok" }]);
    let (mut client, outs) = not_signed_in(grok.clone(), None);
    let [Out::Note(note), Out::Send(sign_in), Out::LookAgain(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "signing-in": "Grok" }));
    assert_eq!(sign_in["method"], "authenticate");
    // It is asked to say where as well: whoever signs in may be on another device.
    let params = json!({ "methodId": "grok.com", "_meta": { "headless": true } });
    assert_eq!(sign_in["params"], params);
    assert!(!client.failed());
    // Signed in, it opens the conversation again.
    let again = client.heard(&answer(sign_in, json!({})));
    assert_eq!(sent(&again)["method"], "session/new");
    let outs = client.heard(&answer(sent(&again), json!({ "sessionId": "theirs" })));
    assert_eq!(reports(&outs), ["activity=idle"]);

    // A conversation being taken up again is taken up again once signed in.
    let (mut client, outs) = not_signed_in(grok.clone(), Some("earlier"));
    let again = client.heard(&answer(asked_among(&outs), json!({})));
    assert_eq!(sent(&again)["method"], "session/load");
    assert_eq!(sent(&again)["params"]["sessionId"], "earlier");

    // Signed in and still refused, the conversation has failed.
    let (mut client, outs) = not_signed_in(grok.clone(), None);
    let again = client.heard(&answer(asked_among(&outs), json!({})));
    let outs = client.heard(&refuse(sent(&again), -32000, "Authentication required"));
    assert!(matches!(outs.as_slice(), [Out::Note(note)] if note.get("error").is_some()));
    assert!(client.failed());
    // A sign-in that did not finish can be tried again: a code is good for minutes.
    let (mut client, outs) = not_signed_in(grok, None);
    let outs = client.heard(&refuse(asked_among(&outs), -32603, "The code has expired"));
    assert_eq!(ways_listed(&outs), ["grok.com"]);
    assert!(!client.failed());
    let outs = client.told(&Order::SignIn("grok.com".to_owned()));
    assert_eq!(asked_among(&outs)["method"], "authenticate");
}

/// The one request among `outs`, whatever is noted and reported with it.
fn asked_among(outs: &[Out]) -> &Value {
    let mut sent = outs.iter().filter_map(|out| match out {
        Out::Send(message) => Some(message),
        _ => None,
    });
    match (sent.next(), sent.next()) {
        (Some(message), None) => message,
        _ => panic!("not one message sent: {outs:?}"),
    }
}

/// The ways of signing in the bridge listed in `outs`, by their ids; the session waits on
/// the person for one.
fn ways_listed(outs: &[Out]) -> Vec<String> {
    let listed = outs.iter().find_map(|out| match out {
        Out::Note(note) => note.pointer("/sign-in/ways")?.as_array(),
        _ => None,
    });
    let listed = listed.unwrap_or_else(|| panic!("{outs:?}"));
    assert!(reports(outs).contains(&"activity=needs-you"), "{outs:?}");
    listed
        .iter()
        .map(|way| way["id"].as_str().unwrap().to_owned())
        .collect()
}

fn several_ways() -> Value {
    json!([
        { "id": "chatgpt", "name": "ChatGPT", "description": "Use ChatGPT to authenticate" },
        { "id": "key", "name": "API Key" },
    ])
}

#[test]
fn the_person_picks_among_several_ways_of_signing_in_and_the_conversation_opens() {
    let (mut client, outs) = not_signed_in(several_ways(), Some("earlier"));
    // The ways are listed as the agent names them, and nothing is tried meanwhile.
    let [Out::Note(note), Out::Report(asks), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(asks, "question=Sign in");
    assert_eq!(
        note["sign-in"]["ways"],
        json!([
            { "id": "chatgpt", "name": "ChatGPT", "about": "Use ChatGPT to authenticate" },
            { "id": "key", "name": "API Key", "about": "" },
        ])
    );
    assert!(!client.failed());
    // A way the agent did not name is no way.
    assert_eq!(client.told(&Order::SignIn("password".to_owned())), []);
    let outs = client.told(&Order::SignIn("key".to_owned()));
    let [Out::Note(note), Out::Send(sign_in), Out::LookAgain(_), Out::Report(works)] =
        outs.as_slice()
    else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "signing-in": "API Key" }));
    assert_eq!(sign_in["params"]["methodId"], "key");
    assert_eq!(works, "activity=working");
    // While the agent signs them in, a second pick does nothing.
    assert_eq!(client.told(&Order::SignIn("chatgpt".to_owned())), []);
    // Signed in, the conversation is taken up as it was being.
    let again = client.heard(&answer(sign_in, json!({})));
    assert_eq!(sent(&again)["method"], "session/load");
    assert_eq!(sent(&again)["params"]["sessionId"], "earlier");
    // No sign-in is wanted any more.
    assert_eq!(client.told(&Order::SignIn("key".to_owned())), []);
}

#[test]
fn a_sign_in_by_a_page_and_a_code_shows_them_and_can_be_stopped() {
    // As Codex's adapter (2.18.0) lists its ways to an app that shows a page.
    let (mut client, outs) = not_signed_in(
        json!([
            { "id": "chat-gpt", "name": "ChatGPT" },
            { "id": "chat-gpt-device-code", "name": "ChatGPT (device code)" },
        ]),
        None,
    );
    assert_eq!(ways_listed(&outs).len(), 2);

    let by_code = Order::SignIn("chat-gpt-device-code".to_owned());
    let outs = client.told(&by_code);
    let Some(Out::Send(asked)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    let asked = asked.clone();
    let sends = |of: &Value| {
        wire::request(
            0,
            "elicitation/create",
            json!({ "mode": "url", "requestId": of["id"], "elicitationId": "e1",
                "url": "https://auth.example/device", "message": "Enter this code: AB-12" }),
        )
    };
    // They picked it, so the agent is told at once that they go, and they are asked nothing.
    let outs = client.heard(&sends(&asked));
    let [Out::Note(page), Out::Send(goes)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(page["page"]["url"], "https://auth.example/device");
    assert_eq!(page["page"]["about"], "Enter this code: AB-12");
    assert_eq!(goes["result"], json!({ "action": "accept" }));

    // Stopped, the agent takes its request back, and the ways are listed again.
    let outs = client.told(&Order::Stop);
    let [Out::Send(stops)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(stops["method"], WITHDRAWN);
    assert_eq!(stops["params"]["requestId"], asked["id"]);
    let cancelled = json!({ "jsonrpc": "2.0", "id": asked["id"],
        "error": { "code": -32800, "message": "Request cancelled" } });
    let outs = client.heard(&cancelled);
    let Some(Out::Note(said)) = outs.first() else {
        panic!("{outs:?}");
    };
    assert_eq!(said["error"]["text"], "The sign-in was stopped.");
    assert_eq!(ways_listed(&outs).len(), 2);
    assert!(!client.failed());

    // Picked again and signed in, the conversation opens.
    let outs = client.told(&by_code);
    let Some(Out::Send(asked)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    let asked = asked.clone();
    client.heard(&sends(&asked));
    let outs = client.heard(&answer(&asked, json!({})));
    assert_eq!(sent(&outs)["method"], "session/new");
}

#[test]
fn a_way_of_signing_in_that_is_refused_leaves_the_person_to_pick_again() {
    let (mut client, _) = not_signed_in(several_ways(), None);
    let outs = client.told(&Order::SignIn("key".to_owned()));
    let outs = client.heard(&refuse(
        asked_among(&outs),
        -32000,
        "Sign-in did not complete",
    ));
    // Why, in the agent's words alone, and the ways again.
    let Some(Out::Note(why)) = outs.first() else {
        panic!("{outs:?}");
    };
    assert_eq!(why["error"]["text"], "Sign-in did not complete");
    assert_eq!(ways_listed(&outs), ["chatgpt", "key"]);
    assert!(!client.failed());
    let outs = client.told(&Order::SignIn("chatgpt".to_owned()));
    let again = client.heard(&answer(asked_among(&outs), json!({})));
    assert_eq!(sent(&again)["method"], "session/new");
}

/// The ways Claude's adapter lists to an app that runs a program to sign in (0.119.0).
fn claude_s_ways() -> Value {
    json!([
        { "id": "claude-ai-login", "name": "Claude Subscription",
          "description": "Use Claude subscription ", "type": "terminal",
          "args": ["--cli", "auth", "login", "--claudeai"] },
        { "id": "console-login", "name": "Anthropic Console",
          "description": "Use Anthropic Console (API usage billing)", "type": "terminal",
          "args": ["--cli", "auth", "login", "--console"], "env": { "ITS": "own" } },
    ])
}

/// A conversation with an agent that has these ways of signing in and closes a conversation
/// when asked, opened as `theirs` though the person is signed out, as Claude's adapter opens
/// one; taken up again when it `resumes` one.
fn opened_signed_out(ways: Value, resumes: Option<&str>) -> Client {
    let (mut client, first) =
        Client::begin("/work", resumes.map(str::to_owned), StartsWith::default());
    let can = json!({ "protocolVersion": 1, "authMethods": ways, "agentCapabilities": {
        "loadSession": true, "sessionCapabilities": { "close": {} } } });
    let open = client.heard(&answer(sent(&first), can));
    client.heard(&answer(sent(&open), json!({ "sessionId": "theirs" })));
    client
}

/// What the person `said`, given to the agent as a turn: the prompt delivered.
fn delivered(outs: &[Out]) -> &Value {
    let mut given = outs.iter().filter_map(|out| match out {
        Out::Deliver(message) => Some(message),
        _ => None,
    });
    match (given.next(), given.next()) {
        (Some(message), None) => message,
        _ => panic!("not one prompt delivered: {outs:?}"),
    }
}

#[test]
fn a_turn_refused_for_want_of_a_sign_in_lists_the_agent_s_ways_and_is_said_again_after() {
    // Claude's adapter opens a conversation for someone signed out and refuses what they say
    // in it. Its ways are its own program to run: before, the person was told to sign in
    // "in a terminal, then reopen the session", and what they said was lost (2026-12-21).
    let mut client = opened_signed_out(claude_s_ways(), None);
    let outs = client.say(words("Hello"));
    let first = delivered(&outs).clone();
    let outs = client.heard(&refuse(&first, -32000, "Authentication required"));
    // Why, in the agent's words alone, and its ways for the person to pick one.
    let Some(Out::Note(why)) = outs.first() else {
        panic!("{outs:?}");
    };
    assert_eq!(why["error"]["text"], "Authentication required");
    assert_eq!(ways_listed(&outs), ["claude-ai-login", "console-login"]);
    assert!(reports(&outs).contains(&"question=Sign in"), "{outs:?}");
    // Nothing is said again yet: it would be refused again.
    assert!(outs
        .iter()
        .all(|out| !matches!(out, Out::Deliver(_) | Out::Send(_))));
    assert!(!client.failed());

    // Picked, the way is the agent's program run as the way has it: the agent is not asked.
    let outs = client.told(&Order::SignIn("claude-ai-login".to_owned()));
    let [Out::Note(note), Out::SignIn(runs), Out::Report(works)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "signing-in": "Claude Subscription" }));
    assert_eq!(runs.arguments, ["--cli", "auth", "login", "--claudeai"]);
    assert_eq!(runs.environment, [from_afar()]);
    assert_eq!(works, "activity=working");
    // While it runs a second pick does nothing, and what is said waits for it.
    assert_eq!(client.told(&Order::SignIn("console-login".to_owned())), []);
    let outs = client.say(words("Are you there?"));
    assert!(matches!(outs.as_slice(), [Out::Keep(_)]), "{outs:?}");

    // It ended well. Nothing was said and answered in the conversation, so a new one is
    // opened in its place, which reads the sign-in as it opens, and the first is closed.
    let again = client.ran(None);
    assert_eq!(sent(&again)["method"], "session/new");
    assert_eq!(sent(&again)["params"]["cwd"], "/work");
    let outs = client.heard(&answer(sent(&again), json!({ "sessionId": "signed-in" })));
    let closes = asked_among(&outs);
    assert_eq!(closes["method"], "session/close");
    assert_eq!(closes["params"]["sessionId"], "theirs");
    // What they said is said again there, as the same thing said: under a number of its own,
    // since the first was answered, and not logged twice.
    let second = delivered(&outs);
    assert_eq!(second["params"]["prompt"], first["params"]["prompt"]);
    assert_eq!(second["params"]["sessionId"], "signed-in");
    assert_ne!(second["id"], first["id"]);
    assert!(reports(&outs).contains(&"activity=working"), "{outs:?}");
    // And what they said meanwhile after it, in its turn.
    let outs = client.heard(&answer(second, json!({ "stopReason": "end_turn" })));
    assert_eq!(
        delivered(&outs)["params"]["prompt"],
        json!(words("Are you there?"))
    );
    // No sign-in is wanted any more, and the program ending twice is nothing.
    assert_eq!(
        client.told(&Order::SignIn("claude-ai-login".to_owned())),
        []
    );
    assert_eq!(client.ran(None), []);
}

#[test]
fn a_conversation_that_holds_something_is_kept_when_the_person_signs_in_again() {
    // Taken up again, what was said before is in it: a new one in its place would lose it.
    let mut client = opened_signed_out(claude_s_ways(), Some("earlier"));
    let outs = client.say(words("Go on"));
    let first = delivered(&outs).clone();
    client.heard(&refuse(&first, -32000, "Authentication required"));
    client.told(&Order::SignIn("claude-ai-login".to_owned()));
    let outs = client.ran(None);
    // Said again in the one open, with no other opened.
    assert_eq!(delivered(&outs)["params"]["sessionId"], "theirs");
    assert!(
        outs.iter().all(|out| !matches!(out, Out::Send(_))),
        "{outs:?}"
    );

    // So is one in which a turn ended well before the agent wanted a sign-in.
    let mut client = opened_signed_out(claude_s_ways(), None);
    let outs = client.say(words("Hello"));
    client.heard(&answer(
        delivered(&outs),
        json!({ "stopReason": "end_turn" }),
    ));
    let outs = client.say(words("And then?"));
    let outs = client.heard(&refuse(delivered(&outs), -32000, "Authentication required"));
    assert_eq!(ways_listed(&outs), ["claude-ai-login", "console-login"]);
    client.told(&Order::SignIn("console-login".to_owned()));
    let outs = client.ran(None);
    assert_eq!(delivered(&outs)["params"]["sessionId"], "theirs");
    assert_eq!(
        delivered(&outs)["params"]["prompt"],
        json!(words("And then?"))
    );
}

#[test]
fn an_earlier_conversation_taken_up_is_kept_when_the_person_signs_in() {
    // It holds what was said before it was taken up, and it is the one the person reads: a
    // new one in its place would take what they say next with none of that.
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let can = json!({ "protocolVersion": 1, "authMethods": claude_s_ways(), "agentCapabilities": {
        "loadSession": true,
        "sessionCapabilities": { "list": {}, "resume": {}, "close": {} } } });
    let new = client.heard(&answer(sent(&first), can));
    client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let outs = client.told(&Order::Earlier("earlier".to_owned()));
    let [Out::Note(_), Out::Send(load)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    let load = load.clone();
    client.heard(&answer(&load, json!({})));
    let outs = client.say(words("And then?"));
    client.heard(&refuse(delivered(&outs), -32000, "Authentication required"));
    client.told(&Order::SignIn("claude-ai-login".to_owned()));
    let outs = client.ran(None);
    assert_eq!(delivered(&outs)["params"]["sessionId"], "earlier");
    assert!(
        outs.iter().all(|out| !matches!(out, Out::Send(_))),
        "{outs:?}"
    );
}

#[test]
fn a_sign_in_program_that_fails_or_is_stopped_leaves_the_person_to_pick_again() {
    let mut client = opened_signed_out(claude_s_ways(), None);
    let outs = client.say(words("Hello"));
    client.heard(&refuse(delivered(&outs), -32000, "Authentication required"));
    let outs = client.told(&Order::SignIn("console-login".to_owned()));
    // The way's own environment goes with its arguments.
    let Some(Out::SignIn(runs)) = outs.get(1) else {
        panic!("{outs:?}");
    };
    assert_eq!(runs.arguments, ["--cli", "auth", "login", "--console"]);
    let its_own = ("ITS".to_owned(), "own".to_owned());
    assert_eq!(runs.environment, [from_afar(), its_own]);
    // Why, in the program's own last words, and the ways again, with nothing failed.
    let outs = client.ran(Some("Login failed: no network"));
    let Some(Out::Note(why)) = outs.first() else {
        panic!("{outs:?}");
    };
    assert_eq!(why["error"]["text"], "Login failed: no network");
    assert_eq!(ways_listed(&outs), ["claude-ai-login", "console-login"]);
    assert!(!client.failed());

    // Stop, while the program waits on the browser, ends the program and nothing else.
    client.told(&Order::SignIn("claude-ai-login".to_owned()));
    assert_eq!(client.told(&Order::Stop), [Out::EndSignIn]);
    let outs = client.ran(Some("The sign-in was stopped."));
    assert_eq!(ways_listed(&outs), ["claude-ai-login", "console-login"]);
    // With no program running, stop is what it was: nothing, between turns.
    assert_eq!(client.told(&Order::Stop), []);

    // Signed in some other way meanwhile, what they say next says the first thing again
    // before it, and a turn that ends well means no sign-in is wanted.
    let outs = client.say(words("Still there?"));
    let again = delivered(&outs).clone();
    assert_eq!(again["params"]["prompt"], json!(words("Hello")));
    let outs = client.heard(&answer(&again, json!({ "stopReason": "end_turn" })));
    assert_eq!(
        delivered(&outs)["params"]["prompt"],
        json!(words("Still there?"))
    );
    assert_eq!(
        client.told(&Order::SignIn("claude-ai-login".to_owned())),
        []
    );
}

#[test]
fn an_agent_that_opens_nothing_signed_out_runs_its_only_program_way_at_once() {
    let only = json!([{ "id": "login", "name": "Its Account", "type": "terminal",
        "args": ["login"] }]);
    let (mut client, outs) = not_signed_in(only, None);
    let [Out::Note(note), Out::SignIn(runs)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "signing-in": "Its Account" }));
    assert_eq!(runs.arguments, ["login"]);
    // One that fails says why, and can be tried again: a code may have run out.
    let outs = client.ran(Some("Login failed"));
    assert!(
        matches!(outs.first(), Some(Out::Note(note)) if note["error"]["text"] == "Login failed")
    );
    assert_eq!(ways_listed(&outs), ["login"]);
    client.told(&Order::SignIn("login".to_owned()));
    // Signed in, the agent is started again, and the conversation opened as it was being.
    let outs = client.ran(None);
    let [Out::StartAgain, Out::Send(hello)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(hello["method"], "initialize");
    let open = client.heard(&answer(hello, json!({ "protocolVersion": 1 })));
    assert_eq!(sent(&open)["method"], "session/new");
}

/// What a program that signs the person in is told: they may be at another computer.
fn from_afar() -> (String, String) {
    (FROM_AFAR.0.to_owned(), FROM_AFAR.1.to_owned())
}

/// The words a program says, of which it `asks` the last.
fn program(lines: &[&str], asks: bool) -> Words {
    Words {
        lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        asks,
        ends: false,
    }
}

#[test]
fn what_the_program_asks_is_asked_of_the_person_until_it_says_something_else_or_ends() {
    let only = json!([{ "id": "login", "name": "Its Account", "type": "terminal" }]);
    let (mut client, _) = not_signed_in(only, None);
    let link = "https://its.example/authorize";
    let asks = |client: &mut Client| {
        let outs = client.program_said(&program(&[link, "Paste code here >"], true));
        let request = outs.iter().find_map(|out| match out {
            Out::Ask(form) => Some(form["id"].clone()),
            _ => None,
        });
        (outs, request.expect("asked"))
    };
    let (outs, first) = asks(&mut client);
    let [Out::Note(note), Out::Ask(form), Out::Report(question), Out::Report(needs)] =
        outs.as_slice()
    else {
        panic!("{outs:?}");
    };
    assert_eq!(note, &json!({ "says": [link] }));
    assert_eq!(form["params"]["message"], "Paste code here >");
    assert_eq!(question, "question=Paste code here >");
    assert_eq!(needs, "activity=needs-you");

    // Asked again, the first is over, and an answer to it is typed to nothing.
    let over =
        |request: &Value, how: &str| Out::Keep(wire::result(request, json!({ "action": how })));
    let (outs, second) = asks(&mut client);
    assert_eq!(outs.first(), Some(&over(&first, "cancel")));
    let reply = |request: &Value, content: Option<Value>| Order::Reply {
        request: request.clone(),
        content,
    };
    assert_eq!(
        client.told(&reply(&first, Some(json!({ "answer": "x" })))),
        []
    );
    // One line is typed, and the log keeps that it was, not what.
    let working = Out::Report("activity=working".to_owned());
    let typed = client.told(&reply(&second, Some(json!({ "answer": " a-code \nmore" }))));
    let kept = over(&second, "accept");
    assert_eq!(
        typed,
        [kept, Out::Type("a-code".to_owned()), working.clone()]
    );
    // Passed over, the program goes on waiting for the page.
    let (_, third) = asks(&mut client);
    let passed = client.told(&reply(&third, None));
    assert_eq!(passed, [over(&third, "decline"), working.clone()]);
    // It goes on to something else, or ends.
    let (_, fourth) = asks(&mut client);
    let outs = client.program_said(&program(&["Checking…"], false));
    assert_eq!(outs.first(), Some(&over(&fourth, "cancel")));
    assert_eq!(outs.last(), Some(&working));
    let (_, fifth) = asks(&mut client);
    assert_eq!(client.ran(None).first(), Some(&over(&fifth, "cancel")));
    assert_eq!(client.program_said(&program(&["Late"], false)), []);
}

#[test]
fn an_agent_that_does_not_say_where_to_sign_in_is_said_to_have_opened_a_browser() {
    let asked = |outs: &[Out]| {
        let number = outs.iter().find_map(|out| match out {
            Out::LookAgain(number) => Some(*number),
            _ => None,
        });
        number.expect("looked at again")
    };
    let only = json!([{ "id": "its", "name": "Its Account" }]);
    let (mut client, outs) = not_signed_in(only.clone(), None);
    let there = [Out::Note(json!({ "signing-in-there": true }))];
    // What it says beside the protocol that is no place to sign in is for whoever made it.
    assert_eq!(client.said_aside(&program(&["INFO started"], false)), []);
    assert_eq!(client.look_again(asked(&outs)), there);
    // One that says where is not.
    let (mut client, outs) = not_signed_in(only, None);
    let says = ["Open https://its.example/device", "Code: AB-12"];
    let shown = client.said_aside(&program(&says, false));
    assert_eq!(shown, [Out::Note(json!({ "says": says }))]);
    assert_eq!(client.look_again(asked(&outs)), []);
    // Signed in, nothing it says there is shown, whatever address it holds.
    let sign_in = asked_among(&outs).clone();
    client.heard(&answer(&sign_in, json!({})));
    assert_eq!(client.said_aside(&program(&says, false)), []);
    assert_eq!(client.look_again(asked(&outs)), []);
}

#[test]
fn a_sign_in_program_named_the_older_way_is_run_as_the_agent_names_it() {
    // GitHub Copilot's, 1.0.129.
    let only = json!([{ "id": "copilot-login", "name": "Log in with Copilot CLI",
        "description": "Run `copilot login` in the terminal",
        "_meta": { "terminal-auth": { "command": "/its/copilot", "args": ["login"],
            "label": "Copilot Login" } } }]);
    let (_, outs) = not_signed_in(only, None);
    let runs = Runs {
        program: Some("/its/copilot".to_owned()),
        arguments: vec!["login".to_owned()],
        // Whoever signs in may be on another device, and can answer it.
        environment: vec![from_afar()],
        typed: true,
    };
    assert!(outs.contains(&Out::SignIn(runs)), "{outs:?}");
}

#[test]
fn the_first_way_to_press_is_an_account_and_not_a_key() {
    // Codex's adapter, 2.18.0, lists the key first.
    let ways = json!([
        { "id": "api-key", "name": "API Key", "description": "Use an API key to authenticate",
          "_meta": { "api-key": { "provider": "openai" } } },
        { "id": "set", "name": "A key set here", "type": "env_var" },
        { "id": "chat-gpt", "name": "ChatGPT" },
    ]);
    let (client, _) = not_signed_in(ways, None);
    assert_eq!(client.first_way(), Some("chat-gpt"));
    let (client, _) = not_signed_in(
        json!([{ "id": "set", "type": "env_var" }, { "id": "also",
        "type": "env_var" }]),
        None,
    );
    assert_eq!(client.first_way(), None);
}

#[test]
fn an_agent_with_no_way_of_signing_in_is_signed_in_to_in_its_own_program() {
    let (client, outs) = not_signed_in(json!([]), Some("earlier"));
    let [Out::Note(note)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert!(note["error"]["text"].as_str().unwrap().contains("Sign in"));
    assert_eq!(client.resumes.as_deref(), Some("earlier"));
    assert!(client.failed());
}

/// A conversation open with an agent that has these `ways` of signing in and signs out.
fn open_signed_in(ways: Value) -> Client {
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let can = json!({ "protocolVersion": 1, "authMethods": ways,
        "agentCapabilities": { "auth": { "logout": {} } } });
    let open = client.heard(&answer(sent(&first), can));
    client.heard(&answer(sent(&open), json!({ "sessionId": "theirs" })));
    client
}

#[test]
fn signing_out_lists_the_ways_of_signing_in_again() {
    let mut client = open_signed_in(several_ways());
    let outs = client.told(&Order::SignOut);
    let [Out::Send(sign_out)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(sign_out["method"], "logout");
    let outs = client.heard(&answer(sign_out, json!({})));
    assert_eq!(
        outs.first(),
        Some(&Out::Note(json!({ "signed-out": true })))
    );
    assert_eq!(ways_listed(&outs), ["chatgpt", "key"]);
    // Signed in again, the conversation that is open goes on: none is opened.
    let outs = client.told(&Order::SignIn("chatgpt".to_owned()));
    let outs = client.heard(&answer(asked_among(&outs), json!({})));
    assert_eq!(outs, [Out::Report("activity=idle".to_owned())]);
    assert!(!client.failed());

    // One way is listed too: the person just signed out, and is not signed in unasked.
    let mut client = open_signed_in(json!([{ "id": "grok.com", "name": "Grok" }]));
    let outs = client.told(&Order::SignOut);
    let outs = client.heard(&answer(sent(&outs), json!({})));
    assert_eq!(ways_listed(&outs), ["grok.com"]);

    // An agent signed in to in its own program lists none.
    let mut client = open_signed_in(json!([]));
    let outs = client.told(&Order::SignOut);
    let outs = client.heard(&answer(sent(&outs), json!({})));
    assert_eq!(outs, [Out::Note(json!({ "signed-out": true }))]);
}

#[test]
fn what_is_said_while_signing_in_again_is_said_once_signed_in() {
    let mut client = open_signed_in(several_ways());
    let outs = client.told(&Order::SignOut);
    client.heard(&answer(sent(&outs), json!({})));
    let asked = client.told(&Order::SignIn("chatgpt".to_owned()));
    let kept = client.say(words("Go on"));
    assert!(matches!(kept.as_slice(), [Out::Keep(_)]), "{kept:?}");
    let outs = client.heard(&answer(asked_among(&asked), json!({})));
    let [Out::Deliver(prompt), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(prompt["params"]["sessionId"], "theirs");
    assert_eq!(working, "activity=working");

    // By the agent's program, in a conversation nothing was said in: in a new one, since the one open
    // may go on as signed out for a while.
    let mut client = opened_signed_out(claude_s_ways(), None);
    client.found_signed_out();
    client.told(&Order::SignIn("claude-ai-login".to_owned()));
    client.say(words("Go on"));
    let again = client.ran(None);
    assert_eq!(sent(&again)["method"], "session/new");
    let outs = client.heard(&answer(sent(&again), json!({ "sessionId": "signed-in" })));
    assert_eq!(delivered(&outs)["params"]["sessionId"], "signed-in");
}

#[test]
fn a_sign_out_the_agent_refuses_or_does_not_offer_changes_nothing() {
    let mut client = open_signed_in(several_ways());
    let outs = client.told(&Order::SignOut);
    let outs = client.heard(&refuse(sent(&outs), -32603, "No network"));
    assert!(matches!(outs.as_slice(), [Out::Note(note)] if note["error"]["text"] == "No network"));
    assert!(!client.failed());
    assert_eq!(client.told(&Order::SignIn("key".to_owned())), []);

    // An agent that does not say it signs out is not asked to.
    let (mut client, first) = Client::begin("/work", None, StartsWith::default());
    let open = client.heard(&answer(sent(&first), json!({ "protocolVersion": 1 })));
    client.heard(&answer(sent(&open), json!({ "sessionId": "theirs" })));
    assert_eq!(client.told(&Order::SignOut), []);
}

#[test]
fn a_conversation_refused_for_another_reason_is_not_a_sign_in() {
    let (mut client, first) =
        Client::begin("/work", Some("earlier".to_owned()), StartsWith::default());
    let can = json!({ "protocolVersion": 1, "agentCapabilities": { "loadSession": true },
        "authMethods": [{ "id": "grok.com", "name": "Grok" }] });
    let load = client.heard(&answer(sent(&first), can));
    // One that can't be taken up again is begun anew, and the sign-in is still there to try.
    let outs = client.heard(&refuse(sent(&load), -32002, "No such session"));
    let [Out::Note(_), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(new["method"], "session/new");
    let outs = client.heard(&refuse(new, -32000, "Authentication required"));
    assert_eq!(asked_among(&outs)["method"], "authenticate");
}

/// The agent says the agent it started in session `agent` stands as `state`.
fn agent_stands(agent: &str, state: Value) -> Value {
    update(json!({ "sessionUpdate": "subagent_update", "sessionId": agent, "state": state }))
}

#[test]
fn the_session_works_while_an_agent_its_agent_started_does() {
    let mut client = open();
    client.say(words("Look into it"));
    // Announced as it starts, it can be stopped on its own.
    let announced = update(
        json!({ "sessionUpdate": "subagent_update", "sessionId": "child",
        "title": "Look into it", "description": "general-purpose",
        "capabilities": { "cancel": {} }, "state": { "state": "running" } }),
    );
    assert!(client.heard(&announced).is_empty());
    // What it says is not what the turn ends with, and its steps do not clear that.
    client.heard(&update(json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": "It runs on." } })));
    let its_words = update_of(
        "child",
        json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": "Reading the logs." } }),
    );
    client.heard(&its_words);
    client.heard(&update_of(
        "child",
        json!({ "sessionUpdate": "tool_call",
        "toolCallId": "c1", "title": "Read app.log" }),
    ));
    // The turn ends with the agent at work: what was said is reported, and the session works on.
    let ended = client.heard(&json!({ "jsonrpc": "2.0", "id": 3,
        "result": { "stopReason": "end_turn" } }));
    assert_eq!(reports(&ended), [r#"said=It runs on."#]);
    // Its question makes the session need the person, and answered it works again.
    let asked = wire::request(
        9,
        "session/request_permission",
        json!({ "sessionId": "child", "toolCall": { "toolCallId": "c2", "title": "rm -rf build" } }),
    );
    assert_eq!(
        reports(&client.heard(&asked)),
        ["allow=rm -rf build;", "activity=needs-you"]
    );
    let allowed = Order::Answer {
        request: json!(9),
        option: Some("allow-once".to_owned()),
    };
    assert_eq!(reports(&client.told(&allowed)), ["activity=working"]);
    // It ends: the session is done.
    let done = client.heard(&agent_stands(
        "child",
        json!({ "state": "idle", "stopReason": "end_turn" }),
    ));
    assert_eq!(reports(&done), ["activity=finished"]);
    // Started again by a message, the session works again.
    let again = client.heard(&agent_stands("child", json!({ "state": "running" })));
    assert_eq!(reports(&again), ["activity=working"]);
}

#[test]
fn stopping_stops_the_agents_its_agent_started_and_one_is_stopped_alone() {
    let mut client = open();
    client.say(words("Fan out"));
    for (agent, cancel) in [
        ("one", json!({})),
        ("two", json!({})),
        ("fixed", Value::Null),
    ] {
        client.heard(&update(
            json!({ "sessionUpdate": "subagent_update", "sessionId": agent,
            "capabilities": { "cancel": cancel }, "state": { "state": "running" } }),
        ));
    }
    // One is stopped alone, its question answered as not answered; another's waits.
    client.heard(&wire::request(
        11,
        "session/request_permission",
        json!({ "sessionId": "one", "toolCall": { "toolCallId": "a", "title": "Fetch" } }),
    ));
    client.heard(&wire::request(
        12,
        "session/request_permission",
        json!({ "sessionId": "two", "toolCall": { "toolCallId": "b", "title": "Fetch" } }),
    ));
    let outs = client.told(&Order::StopAgent("one".to_owned()));
    let [Out::Send(cancel), Out::Send(unanswered)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "one");
    assert_eq!(unanswered["id"], 11);
    // One its agent does not let be stopped, or one not at work, is not.
    assert!(client
        .told(&Order::StopAgent("fixed".to_owned()))
        .is_empty());
    client.heard(&agent_stands(
        "one",
        json!({ "state": "idle", "stopReason": "cancelled" }),
    ));
    assert!(client.told(&Order::StopAgent("one".to_owned())).is_empty());
    // Stopping stops the turn and each agent still at work that can be stopped.
    let outs = client.told(&Order::Stop);
    let cancelled: Vec<&Value> = outs
        .iter()
        .filter_map(|out| match out {
            Out::Send(sent) if sent["method"] == "session/cancel" => {
                Some(&sent["params"]["sessionId"])
            }
            _ => None,
        })
        .collect();
    assert_eq!(cancelled, [&json!("theirs"), &json!("two")]);
    assert!(outs
        .iter()
        .any(|out| matches!(out, Out::Send(sent) if sent["id"] == 12)));
    // With the turn over and an agent still at work, stopping still stops it.
    client.heard(&json!({ "jsonrpc": "2.0", "id": 3, "result": { "stopReason": "cancelled" } }));
    let outs = client.told(&Order::Stop);
    assert_eq!(sent(&outs)["params"]["sessionId"], "two");
}

/// The agent says a piece of its work is over, as Claude's adapter does.
fn work_is_over() -> Value {
    update(
        json!({ "sessionUpdate": "usage_update", "used": 10, "size": 100,
        "cost": { "amount": 0.1, "currency": "USD" } }),
    )
}

fn says(text: &str) -> Value {
    update(json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": text } }))
}

fn does(id: &str) -> Value {
    update(json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": "Build" }))
}

/// A conversation whose agent answered once and says when its work is over.
fn answered_once() -> Client {
    let mut client = open();
    client.say(words("Build it"));
    assert_eq!(client.heard(&says("It builds in the background.")), []);
    // While the person's words are being answered, their answer is what ends the turn.
    assert_eq!(client.heard(&work_is_over()), []);
    let ended = client.heard(&json!({ "jsonrpc": "2.0", "id": 3,
        "result": { "stopReason": "end_turn" } }));
    assert_eq!(reports(&ended).last(), Some(&"activity=finished"));
    client
}

#[test]
fn the_session_works_while_its_agent_goes_on_by_itself() {
    let mut client = answered_once();
    // How full it is, and more of a step that was begun before, begin nothing.
    let fuller = json!({ "sessionUpdate": "usage_update", "used": 20, "size": 100 });
    assert_eq!(client.heard(&update(fuller)), []);
    let more = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t0",
        "status": "completed" });
    assert_eq!(client.heard(&update(more)), []);
    // The build ended, and it goes on: said once, until it says that is over.
    assert_eq!(reports(&client.heard(&does("t1"))), ["activity=working"]);
    assert_eq!(client.heard(&says("Built. ")), []);
    assert_eq!(client.heard(&says("All tests pass.")), []);
    assert_eq!(
        reports(&client.heard(&work_is_over())),
        ["said=Built. All tests pass.", "activity=finished"]
    );
    // It asks for leave as it does so: answered, the session works again.
    client.heard(&does("t2"));
    let asked = client.heard(&wire::request(
        9,
        "session/request_permission",
        json!({ "sessionId": "theirs", "toolCall": { "title": "rm -rf build" } }),
    ));
    assert!(reports(&asked).contains(&"activity=needs-you"));
    let allowed = client.told(&Order::Answer {
        request: json!(9),
        option: Some("once".to_owned()),
    });
    assert_eq!(reports(&allowed), ["activity=working"]);
}

#[test]
fn what_an_agent_does_by_itself_is_stopped_as_a_turn_is() {
    let mut client = answered_once();
    assert_eq!(client.told(&Order::Stop), []);
    client.heard(&does("t1"));
    let stopped = client.told(&Order::Stop);
    assert_eq!(asked_among(&stopped)["method"], "session/cancel");
    assert_eq!(reports(&stopped), ["activity=finished"]);
}

#[test]
fn leaving_a_conversation_stops_what_its_agent_does_there_by_itself() {
    for leaves in [Order::Fresh, Order::Earlier("another".to_owned())] {
        let mut client = answered_once();
        client.takes_up = Some("session/load");
        client.heard(&does("t1"));
        let outs = client.told(&leaves);
        let Out::Send(told) = &outs[0] else {
            panic!("nothing was told first: {outs:?}");
        };
        assert_eq!(told["method"], "session/cancel");
        assert_eq!(told["params"]["sessionId"], "theirs");
        assert!(reports(&outs).contains(&"activity=finished"));
        // The last it says there is of no conversation that is open.
        let late = says("Deployed.");
        assert!(!client.keeps(&late));
        assert_eq!(client.heard(&late), []);
        // None was opened, so that one is open still, and is heard again.
        let id = outs.iter().find_map(|out| match out {
            Out::Send(sent) => sent.get("id").cloned(),
            _ => None,
        });
        client.heard(&json!({ "jsonrpc": "2.0", "id": id,
            "error": { "code": -32000, "message": "No." } }));
        assert!(client.keeps(&late));
        assert_eq!(reports(&client.heard(&late)), ["activity=working"]);
    }
}

/// The agent's answer to the one thing in `outs` that it was asked.
fn agreed(outs: &[Out], result: Value) -> Value {
    let id = outs.iter().find_map(|out| match out {
        Out::Send(sent) => sent.get("id").cloned(),
        _ => None,
    });
    wire::result(&id.expect("something was asked"), result)
}

#[test]
fn a_conversation_left_is_closed_and_all_there_after_a_mistaken_clear() {
    let mut client = answered_once();
    client.takes_up = Some("session/load");
    client.closes = true;
    let closed = |outs: &[Out]| {
        let sent = outs.iter().find_map(|out| match out {
            Out::Send(sent) if sent["method"] == "session/close" => Some(sent),
            _ => None,
        });
        sent.map(|sent| sent["params"]["sessionId"].clone())
    };
    // What it left running there would set the agent to work again: that ends with it.
    let outs = client.told(&Order::Fresh);
    let outs = client.heard(&agreed(&outs, json!({ "sessionId": "new" })));
    assert_eq!(closed(&outs), Some(json!("theirs")));
    assert!(!client.keeps(&does("t1")));
    assert_eq!(client.heard(&does("t1")), []);
    // What it still asks there is answered with no choice, and holds nothing up.
    let asks = json!({ "jsonrpc": "2.0", "id": 90, "method": "session/request_permission",
        "params": { "sessionId": "theirs", "toolCall": { "title": "Deploy" } } });
    let none = json!({ "outcome": { "outcome": "cancelled" } });
    assert_eq!(
        client.heard(&asks),
        [Out::Deliver(wire::result(&json!(90), none))]
    );
    // Taken up again, it is said again before the agent answers, and is what shows.
    let outs = client.told(&Order::Earlier("theirs".to_owned()));
    assert!(client.keeps(&says("It builds in the background.")));
    let outs = client.heard(&agreed(&outs, json!({})));
    assert_eq!(closed(&outs), Some(json!("new")));
    assert_eq!(reports(&client.heard(&does("t2"))), ["activity=working"]);
}

#[test]
fn going_back_stops_what_an_agent_does_by_itself_first() {
    let mut client = answered_once();
    client.heard(&does("t1"));
    let outs = client.told(&Order::Back("before:m1".to_owned()));
    let sent = outs.iter().filter_map(|out| match out {
        Out::Send(sent) => sent["method"].as_str(),
        _ => None,
    });
    assert_eq!(sent.collect::<Vec<_>>(), ["session/cancel", GO_BACK]);
    // It is not at work by itself any more.
    assert_eq!(client.told(&Order::Stop), []);
}

#[test]
fn an_agent_started_that_ends_leaves_the_session_at_work_while_its_agent_goes_on() {
    let mut client = answered_once();
    client.heard(&agent_stands("child", json!({ "state": "running" })));
    // It is at work already for the one it started.
    assert_eq!(client.heard(&does("t1")), []);
    let idle = agent_stands(
        "child",
        json!({ "state": "idle", "stopReason": "end_turn" }),
    );
    assert_eq!(client.heard(&idle), []);
    assert_eq!(
        reports(&client.heard(&work_is_over())),
        ["activity=finished"]
    );
}

#[test]
fn words_said_while_an_agent_goes_on_by_itself_end_with_their_own_answer() {
    let mut client = answered_once();
    client.heard(&does("t1"));
    let outs = client.say(words("And ship it"));
    let id = outs
        .iter()
        .find_map(|out| match out {
            Out::Deliver(sent) => Some(sent["id"].clone()),
            _ => None,
        })
        .expect("said at once");
    // What it did by itself is over, and it answers them.
    assert_eq!(client.heard(&work_is_over()), []);
    let ended = client.heard(&json!({ "jsonrpc": "2.0", "id": id,
        "result": { "stopReason": "end_turn" } }));
    assert_eq!(reports(&ended).last(), Some(&"activity=finished"));
}

#[test]
fn an_agent_that_never_says_its_work_is_over_is_not_left_at_work() {
    let mut client = open();
    client.say(words("Build it"));
    client.heard(&json!({ "jsonrpc": "2.0", "id": 3, "result": { "stopReason": "end_turn" } }));
    assert_eq!(client.heard(&does("t1")), []);
    // Nor does what is left of a conversation the person is no longer in count.
    let mut client = answered_once();
    let late = update_of(
        "another",
        json!({ "sessionUpdate": "tool_call", "toolCallId": "t1" }),
    );
    assert_eq!(client.heard(&late), []);
}

#[test]
fn a_turn_that_ends_before_what_was_asked_is_done_waits_on_the_person() {
    for (reason, why) in [
        ("refusal", "declined"),
        ("max_tokens", "cut off"),
        ("max_turn_requests", "most steps"),
    ] {
        let mut client = open();
        client.say(words("Go"));
        let ended = client.heard(&json!({ "jsonrpc": "2.0", "id": 3,
            "result": { "stopReason": reason } }));
        assert!(
            matches!(&ended[0], Out::Note(note)
                if note["error"]["text"].as_str().is_some_and(|text| text.contains(why))),
            "{ended:?}"
        );
        assert!(reports(&ended).contains(&"activity=needs-you"), "{reason}");
        assert!(!reports(&ended).contains(&"activity=finished"), "{reason}");
    }
}

#[test]
fn agents_at_work_in_a_conversation_cleared_are_stopped_and_hold_the_session_no_longer() {
    let mut client = open();
    client.say(words("Fan out"));
    client.heard(&update(
        json!({ "sessionUpdate": "subagent_update", "sessionId": "one",
        "capabilities": { "cancel": {} }, "state": { "state": "running" } }),
    ));
    client.heard(&wire::request(
        11,
        "session/request_permission",
        json!({ "sessionId": "one", "toolCall": { "toolCallId": "a", "title": "Fetch" } }),
    ));
    client.heard(&json!({ "jsonrpc": "2.0", "id": 3, "result": { "stopReason": "end_turn" } }));
    // Cleared while it works on: it is stopped, its question answered as not answered, and the
    // session is done before the new conversation begins.
    let outs = client.told(&Order::Fresh);
    let [Out::Send(cancel), Out::Send(unanswered), Out::Report(done), Out::Note(_), Out::Send(new)] =
        outs.as_slice()
    else {
        panic!("{outs:?}");
    };
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "one");
    assert_eq!(unanswered["id"], 11);
    assert_eq!(done, "activity=finished");
    assert_eq!(new["method"], "session/new");
    // Whatever it says after, it neither sets the session working nor is stopped again.
    client.heard(&answer(new, json!({ "sessionId": "fresh" })));
    assert!(client
        .heard(&agent_stands("one", json!({ "state": "running" })))
        .is_empty());
    assert!(client.told(&Order::Stop).is_empty());
}

#[test]
fn an_agent_said_again_as_a_conversation_is_taken_up_is_not_at_work() {
    let (mut client, first) =
        Client::begin("/work", Some("before".to_owned()), StartsWith::default());
    let can = json!({ "protocolVersion": 1, "agentCapabilities": { "loadSession": true } });
    let load = client.heard(&answer(sent(&first), can));
    assert_eq!(sent(&load)["method"], "session/load");
    // The agent that ran it went with it: said again running, it is not counted.
    client.heard(&agent_stands("child", json!({ "state": "running" })));
    let outs = client.heard(&answer(sent(&load), json!({})));
    assert_eq!(reports(&outs), ["activity=idle"]);
    assert!(client.told(&Order::Stop).is_empty());
}

/// An agent's answer that says the model and the effort it is set to.
fn set_as(model: &str, effort: &str) -> Value {
    let option = |id: &str, category: &str, current: &str, values: Value| {
        json!({ "id": id, "category": category, "type": "select",
            "currentValue": current, "options": values })
    };
    json!({ "sessionId": "theirs", "configOptions": [
        option("model", "model", model, json!([{ "value": "opus" }, { "value": "fable" }])),
        option("effort", "thought_level", effort,
            json!([{ "value": "medium" }, { "value": "high" }, { "value": "max" }])),
    ] })
}

/// What is done as a conversation opens for a person who last picked fable, thinking hard, and
/// has said something already; `sets` is asked for it.
fn opens_after_a_pick(sets: &[(&str, &str)]) -> (Client, Vec<Out>) {
    let sets = sets
        .iter()
        .map(|(one, other)| ((*one).to_owned(), (*other).to_owned()));
    let starts_with = StartsWith {
        sets: sets.collect(),
        adds: Vec::new(),
    };
    let (mut client, first) = Client::begin("/work", None, starts_with);
    let picked = [("model", "fable"), ("thought_level", "high")];
    client.carry(
        picked
            .map(|(one, other)| (one.to_owned(), other.to_owned()))
            .into(),
    );
    let new = client.heard(&answer(sent(&first), json!({})));
    client.say(words("Hello"));
    let outs = client.heard(&answer(sent(&new), set_as("opus", "medium")));
    (client, outs)
}

#[test]
fn a_new_conversation_is_set_to_the_model_and_effort_last_picked_before_anything_is_said() {
    let (mut client, outs) = opens_after_a_pick(&[]);
    let [Out::Report(_), Out::Note(settles), Out::Send(model)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(settles, &json!({ "settles": true }));
    assert_eq!(model["params"]["configId"], "model");
    assert_eq!(model["params"]["value"], "fable");
    // The effort only once the model is set: which there are depends on it.
    let outs = client.heard(&answer(model, set_as("fable", "medium")));
    let effort = sent(&outs).clone();
    assert_eq!(effort["params"]["configId"], "effort");
    assert_eq!(effort["params"]["value"], "high");
    let outs = client.heard(&answer(&effort, set_as("fable", "high")));
    let [Out::Note(settled), Out::Next(_), Out::Deliver(prompt), Out::Report(_)] = outs.as_slice()
    else {
        panic!("{outs:?}");
    };
    assert_eq!(settled, &json!({ "settles": false }));
    assert_eq!(prompt["params"]["prompt"][0]["text"], "Hello");
}

#[test]
fn a_carried_option_the_agent_refuses_or_the_command_names_is_left_as_it_is() {
    // Refused, the conversation goes on with what the agent has.
    let (mut client, outs) = opens_after_a_pick(&[("effort", "medium")]);
    let [_, Out::Note(_), Out::Send(asked)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(asked["params"]["configId"], "effort");
    let outs = client.heard(&answer(asked, set_as("opus", "medium")));
    let [Out::Send(model)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(model["params"]["configId"], "model");
    let outs = client.heard(&refuse(model, -32602, "No such model"));
    // The effort is the command's, so nothing more is set, and what was said is said.
    let [Out::Note(_), Out::Next(_), Out::Deliver(_), Out::Report(_)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert!(!client.failed());
}

#[test]
fn what_the_person_picks_is_what_the_next_conversation_starts_with() {
    let mut client = open();
    let pick = |client: &mut Client, value: &str, now: Value| {
        let set = Order::Set {
            option: "effort".to_owned(),
            value: json!(value),
        };
        let outs = client.told(&set);
        client.heard(&answer(sent(&outs), now))
    };
    let outs = pick(&mut client, "high", set_as("opus", "high"));
    assert!(matches!(outs.as_slice(), [Out::Next(_)]), "{outs:?}");
    // The hardest is for this conversation alone.
    assert_eq!(pick(&mut client, "max", set_as("opus", "max")), []);
    // Cleared, the new one is set to what was picked last.
    let outs = client.told(&Order::Fresh);
    let [Out::Note(_), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&answer(new, set_as("opus", "medium")));
    let [Out::Note(_), Out::Send(effort)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(effort["params"]["value"], "high");
}

/// A conversation that starts in plan mode with the careful model, as far as its opening.
fn begin_with_options() -> (Client, Vec<Out>) {
    let set = |option: &str, value: &str| (option.to_owned(), value.to_owned());
    let starts_with = vec![set("mode", "plan"), set("model", "smart")];
    let starts_with = StartsWith {
        sets: starts_with,
        adds: Vec::new(),
    };
    let (mut client, first) = Client::begin("/work", None, starts_with);
    let new = client.heard(&answer(sent(&first), json!({})));
    (client, new)
}

#[test]
fn the_options_a_conversation_starts_with_are_set_before_anything_is_said() {
    let (mut client, new) = begin_with_options();
    // Said while the agent still starts.
    client.say(words("Plan the move"));
    let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let [Out::Report(idle), Out::Note(settles), Out::Send(mode), Out::Send(model)] =
        outs.as_slice()
    else {
        panic!("{outs:?}");
    };
    assert_eq!(idle, "activity=idle");
    // Until they are, what the agent says it is set to is not what it will be.
    assert_eq!(settles, &json!({ "settles": true }));
    assert_eq!(mode["method"], "session/set_config_option");
    assert_eq!(
        mode["params"],
        json!({ "sessionId": "theirs", "configId": "mode", "value": "plan" })
    );
    assert_eq!(model["params"]["configId"], "model");
    assert_eq!(model["params"]["value"], "smart");
    // What was said waits for the last of them: no turn begins in another mode.
    assert_eq!(client.heard(&answer(mode, json!({}))), []);
    let outs = client.heard(&answer(model, json!({})));
    let [Out::Note(settled), Out::Deliver(prompt), Out::Report(working)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(settled, &json!({ "settles": false }));
    assert_eq!(prompt["params"]["prompt"][0]["text"], "Plan the move");
    assert_eq!(working, "activity=working");
}

#[test]
fn an_option_the_agent_refuses_to_start_with_fails_the_conversation() {
    let (mut client, new) = begin_with_options();
    client.say(words("Plan the move"));
    let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let [_, Out::Note(_), Out::Send(mode), Out::Send(model)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&refuse(mode, -32602, "Invalid mode."));
    assert_eq!(
        outs,
        [Out::Note(json!({ "error": {
            "text": "The agent can't start with mode set to plan: Invalid mode.",
            "code": -32602,
        } }))]
    );
    assert!(client.failed());
    // Nothing is said in the mode it is in instead, whatever else is answered.
    assert_eq!(client.heard(&answer(model, json!({}))), []);
    assert!(client.say(words("Go on")).is_empty());
}

#[test]
fn a_conversation_cleared_or_taken_up_starts_with_the_same_options() {
    let starts_with = StartsWith {
        sets: vec![("mode".to_owned(), "plan".to_owned())],
        adds: Vec::new(),
    };
    let (mut client, first) = Client::begin("/work", None, starts_with);
    let can = json!({ "protocolVersion": 1, "agentCapabilities": { "loadSession": true } });
    let new = client.heard(&answer(sent(&first), can));
    let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
    let [_, Out::Note(_), Out::Send(mode)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    client.heard(&answer(mode, json!({})));

    // Cleared: to the agent the new conversation is in its usual mode until told.
    let outs = client.told(&Order::Fresh);
    let [Out::Note(_), Out::Send(new)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    client.say(words("Start over"));
    let outs = client.heard(&answer(new, json!({ "sessionId": "fresh" })));
    let [Out::Note(_), Out::Send(mode)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(
        mode["params"],
        json!({ "sessionId": "fresh", "configId": "mode", "value": "plan" })
    );
    let outs = client.heard(&answer(mode, json!({})));
    let [Out::Note(_), Out::Deliver(turn), ..] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(turn["params"]["sessionId"], "fresh");
    let turn = turn.clone();
    client.heard(&answer(&turn, json!({ "stopReason": "end_turn" })));

    // An earlier one taken up in its place: the same.
    let outs = client.told(&Order::Earlier("earlier".to_owned()));
    let [Out::Note(_), Out::Send(load)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    let outs = client.heard(&answer(load, json!({})));
    let [Out::Note(_), Out::Send(mode)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(
        mode["params"],
        json!({ "sessionId": "earlier", "configId": "mode", "value": "plan" })
    );
}

/// A conversation that starts with two folders added, with an agent that says what `can`.
fn begin_with_folders(can: Value) -> (Client, Vec<Out>) {
    let starts_with = StartsWith {
        sets: Vec::new(),
        adds: vec!["/Users/me/My notes".to_owned(), "/b".to_owned()],
    };
    let (mut client, first) = Client::begin("/work", None, starts_with);
    let outs = client.heard(&answer(sent(&first), can));
    (client, outs)
}

#[test]
fn every_conversation_is_opened_in_the_folders_added_to_it() {
    let can = json!({ "protocolVersion": 1, "agentCapabilities": { "loadSession": true,
        "sessionCapabilities": { "additionalDirectories": {} } } });
    let (mut client, new) = begin_with_folders(can);
    let new = sent(&new);
    assert_eq!(new["method"], "session/new");
    let folders = json!(["/Users/me/My notes", "/b"]);
    assert_eq!(
        new["params"],
        json!({ "cwd": "/work", "mcpServers": [], "additionalDirectories": folders })
    );
    client.heard(&answer(new, json!({ "sessionId": "theirs" })));
    // An earlier one taken up, and a new one begun in its place, are opened in them too.
    let outs = client.told(&Order::Earlier("old".to_owned()));
    let [Out::Note(_), Out::Send(load)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(load["params"]["sessionId"], "old");
    assert_eq!(load["params"]["additionalDirectories"], folders);
    client.heard(&answer(load, json!({})));
    let outs = client.told(&Order::Fresh);
    let [Out::Note(_), Out::Send(fresh)] = outs.as_slice() else {
        panic!("{outs:?}");
    };
    assert_eq!(fresh["params"]["additionalDirectories"], folders);

    // With none added, an agent is told of none.
    let (mut plain, first) = Client::begin("/work", None, StartsWith::default());
    let new = plain.heard(&answer(sent(&first), json!({})));
    assert_eq!(
        sent(&new)["params"],
        json!({ "cwd": "/work", "mcpServers": [] })
    );
}

#[test]
fn an_agent_that_works_in_one_folder_only_opens_no_conversation_with_one_added() {
    let (client, outs) = begin_with_folders(json!({ "protocolVersion": 1 }));
    assert_eq!(
        outs,
        [Out::Note(json!({ "error": {
            "text": "The agent can't start with a folder added: it works in one folder only.",
            "code": null,
        } }))]
    );
    assert!(client.failed());
}

#[test]
fn missed_steers_are_delivered_in_the_order_spoken() {
    for order in [[0, 1], [1, 0]] {
        let (mut client, prompt) = open_steering();
        let steers = ["First", "Second"].map(|text| sent(&client.say(words(text))).clone());
        client.heard(&answer(&prompt, json!({ "stopReason": "end_turn" })));
        let missed = json!({ "outcome": "promptRequired" });
        client.heard(&answer(&steers[order[0]], missed.clone()));
        let outs = client.heard(&answer(&steers[order[1]], missed));
        let Some(Out::Deliver(first)) = outs.first() else {
            panic!("{outs:?}");
        };
        assert_eq!(first["params"]["prompt"][0]["text"], "First");
        let outs = client.heard(&answer(first, json!({ "stopReason": "end_turn" })));
        let Some(Out::Deliver(second)) = outs.get(1) else {
            panic!("{outs:?}");
        };
        assert_eq!(second["params"]["prompt"][0]["text"], "Second");
    }
}

/// A pipe named as a picture is no picture: it stays a link and is never opened, so the
/// conversation still opens. (crates/northroom-bridge/src/client/tests.rs)
#[cfg(unix)]
#[test]
fn a_pipe_named_as_a_picture_said_first_stays_a_link() {
    let folder = tempfile::tempdir().expect("folder");
    let pipe = folder.path().join("shot.png");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    let files = [pipe.to_string_lossy().into_owned()];
    let (told, hears) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut client, first) = Client::begin("/work", None, StartsWith::default());
        client.say(attach::blocks("", &files, client.takes_pictures()));
        let can = json!({ "agentCapabilities": { "promptCapabilities": { "image": true } } });
        let new = client.heard(&answer(sent(&first), can));
        let outs = client.heard(&answer(sent(&new), json!({ "sessionId": "theirs" })));
        let kind = outs.iter().find_map(|out| match out {
            Out::Deliver(prompt) => Some(prompt["params"]["prompt"][0]["type"].clone()),
            _ => None,
        });
        let _ = told.send(kind);
    });
    let kind = hears
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the agent's first answer was never handled: the pipe is being read");
    assert_eq!(kind.expect("a prompt"), "resource_link");
}
