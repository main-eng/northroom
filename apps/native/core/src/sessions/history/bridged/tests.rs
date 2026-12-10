use super::super::{Live, Part, Reading};
use northroom_bridge::log::{self, Log};
use serde_json::{json, Value};

const ID: &str = "3f2a6c1e-0b7d-4e55-9a41-c91d2f6e8b10";

/// A folder the bridge keeps its files in, with a log of the conversation `ID`.
fn kept() -> (tempfile::TempDir, Log) {
    let folder = tempfile::tempdir().expect("folder");
    let log = Log::open(&log::file(folder.path(), ID)).expect("log");
    (folder, log)
}

fn reading(folder: &tempfile::TempDir) -> Reading {
    let mut reading = Reading::bridged(folder.path(), ID).expect("a log");
    reading.catch_up();
    reading
}

fn prompt(id: u64, blocks: Value) -> Value {
    json!({ "id": id, "method": "session/prompt",
        "params": { "sessionId": "theirs", "prompt": blocks } })
}

fn update(update: Value) -> Value {
    json!({ "method": "session/update", "params": { "sessionId": "theirs", "update": update } })
}

fn chunk(text: &str) -> Value {
    update(json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": text } }))
}

fn step(id: &str, title: &str) -> Value {
    update(json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": title }))
}

fn you(text: &str) -> Part {
    Part::You {
        text: text.to_owned(),
    }
}

fn did(steps: &[&str]) -> Part {
    Part::Did {
        steps: steps.iter().map(|step| (*step).to_owned()).collect(),
    }
}

#[test]
fn a_log_reads_as_what_was_said_and_done() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&json!({ "id": 1, "method": "initialize", "params": {} }));
    log.got(&json!({ "id": 1, "result": { "protocolVersion": 1 } }));
    log.sent(&prompt(
        3,
        json!([
            { "type": "text", "text": "What is in these?" },
            { "type": "image", "mimeType": "image/png", "uri": "file:///tmp/a%20shot.png" },
            { "type": "resource_link", "uri": "file:///tmp/notes.md", "name": "notes.md" },
        ]),
    ));
    log.got(&chunk("\nLet me "));
    log.got(&chunk("look."));
    log.got(&step("t1", "Terminal"));
    log.got(&step("t2", "Read notes.md"));
    // What a step is called can come after it began.
    log.got(&update(
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1",
        "title": "ls  -la\n/tmp", "status": "completed" }),
    ));
    log.got(&update(
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t2",
        "status": "completed" }),
    ));
    log.got(&update(json!({ "sessionUpdate": "agent_thought_chunk",
        "content": { "type": "text", "text": "Hm." } })));
    log.got(&chunk("A shot and **notes**."));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));

    let reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [
            you("What is in these?\n\na shot.png, notes.md"),
            Part::Said {
                text: "Let me look.".to_owned()
            },
            did(&["ls -la /tmp", "Read notes.md"]),
            Part::Said {
                text: "A shot and **notes**.".to_owned()
            },
        ]
    );
    assert_eq!(reading.live(), &Live::default());
}

#[test]
fn what_the_agent_offers_is_what_it_said_last() {
    let (folder, mut log) = kept();
    let options = |model: &str| {
        json!([
            { "id": "model", "name": "Model", "category": "model", "type": "select",
              "currentValue": model, "options": [
                { "value": "fast", "name": "Fast", "description": "Quick answers" },
                { "value": "smart", "name": "Smart" },
              ] },
            { "id": "mode", "name": "Mode", "category": "mode", "type": "select",
              "currentValue": "agent", "options": [
                { "group": "usual", "name": "Usual", "options": [
                    { "value": "agent", "name": "Agent" },
                    { "value": "read-only", "name": "Read only" },
                ] },
              ] },
            // Not one the person sets by name: a switch, and an option of no known kind.
            { "id": "fast-mode", "category": "speed", "type": "boolean", "currentValue": true },
            { "id": "agent", "type": "select", "currentValue": "a", "options": [] },
        ])
    };
    log.got(&json!({ "id": 2, "result": { "sessionId": "theirs",
        "configOptions": options("smart"),
        "modes": { "currentModeId": "agent", "availableModes": [{ "id": "agent" }] } } }));
    log.got(&update(
        json!({ "sessionUpdate": "available_commands_update",
        "availableCommands": [
            { "name": "review", "description": "Review the changes", "input": null },
            { "name": "plan", "description": "Plan the work", "input": { "hint": "what" } },
        ] }),
    ));
    let first = reading(&folder);
    let live = first.live();
    let names: Vec<&str> = live
        .commands
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert_eq!(names, ["review", "plan"]);
    assert_eq!(live.commands[0].about, "Review the changes");
    let ids: Vec<&str> = live
        .settings
        .iter()
        .map(|setting| setting.id.as_str())
        .collect();
    assert_eq!(ids, ["model", "mode"]);
    assert_eq!(live.settings[0].current, "smart");
    assert_eq!(live.settings[0].values[0].about, "Quick answers");
    assert_eq!(live.settings[0].values[1].name, "Smart");
    // Values listed in groups are the values all the same.
    assert_eq!(live.settings[1].values.len(), 2);
    assert!(!live.settings[1].mode);

    // One set: the agent gives them all again, and each change is another revision.
    log.got(&json!({ "id": 5, "result": { "configOptions": options("fast") } }));
    let again = reading(&folder);
    assert_eq!(again.live().settings[0].current, "fast");
    assert!(again.live().revision > live.revision);
}

#[test]
fn an_agent_with_modes_alone_has_them_as_its_one_option() {
    let (folder, mut log) = kept();
    log.got(
        &json!({ "id": 2, "result": { "sessionId": "theirs", "configOptions": null,
        "modes": { "currentModeId": "ask", "availableModes": [
            { "id": "ask", "name": "Ask", "description": "Asks first" },
            { "id": "code", "name": "Code" },
        ] } } }),
    );
    log.got(&update(
        json!({ "sessionUpdate": "current_mode_update", "currentModeId": "code" }),
    ));
    let reading = reading(&folder);
    let [modes] = reading.live().settings.as_slice() else {
        panic!("{:?}", reading.live().settings);
    };
    assert!(modes.mode);
    assert_eq!(
        (modes.id.as_str(), modes.current.as_str()),
        ("mode", "code")
    );
    assert_eq!(modes.values[0].about, "Asks first");
}

#[test]
fn what_the_agent_asks_is_asked_until_it_is_settled() {
    let ask = |id: u64| {
        json!({ "id": id, "method": "session/request_permission", "params": {
            "sessionId": "theirs",
            "toolCall": { "toolCallId": "t1", "title": "rm -rf old" },
            "options": [
                { "optionId": "allow-once", "name": "Yes", "kind": "allow_once" },
                { "optionId": "reject", "name": "No", "kind": "reject_once" },
            ] } })
    };
    let asked = |log: &mut Log| {
        let (folder, mut fresh) = kept();
        std::mem::swap(log, &mut fresh);
        log.sent(&prompt(3, json!([{ "type": "text", "text": "Clean up" }])));
        log.got(&ask(41));
        folder
    };
    let (_unused, mut log) = kept();

    let folder = asked(&mut log);
    let reading_now = reading(&folder);
    let [ask_now] = reading_now.live().asks.as_slice() else {
        panic!("{:?}", reading_now.live().asks);
    };
    assert_eq!(ask_now.request, json!(41));
    assert_eq!(ask_now.title, "rm -rf old");
    let names: Vec<&str> = ask_now
        .choices
        .iter()
        .map(|choice| choice.name.as_str())
        .collect();
    assert_eq!(names, ["Yes", "No"]);
    assert_eq!(ask_now.choices[0].id, "allow-once");

    // The person answers it.
    log.sent(
        &json!({ "id": 41, "result": { "outcome": { "outcome": "selected",
        "optionId": "allow-once" } } }),
    );
    assert!(reading(&folder).live().asks.is_empty());
    // The agent takes it back.
    let folder = asked(&mut log);
    log.got(&json!({ "method": "$/cancel_request", "params": { "requestId": 41 } }));
    assert!(reading(&folder).live().asks.is_empty());
    // The turn ends under it.
    let folder = asked(&mut log);
    log.got(&json!({ "id": 3, "result": { "stopReason": "cancelled" } }));
    assert!(reading(&folder).live().asks.is_empty());
}

#[test]
fn what_the_bridge_notes_for_the_person_is_a_step() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.note(&json!({ "fetching": "Claude Agent" }));
    log.note(&json!({ "anew": true }));
    log.note(&json!({ "error": { "text": "Authentication required", "code": -32000 } }));
    log.note(&json!({ "ended": 0 }));
    let reading = reading(&folder);
    let [Part::Did { steps }] = reading.parts() else {
        panic!("{:?}", reading.parts());
    };
    assert_eq!(steps.len(), 3);
    assert!(steps[0].contains("Claude Agent"));
    assert_eq!(steps[2], "Authentication required");
}

#[test]
fn a_conversation_the_bridge_keeps_no_log_of_has_none() {
    let (folder, _log) = kept();
    assert!(Reading::bridged(folder.path(), "another").is_none());
    assert!(Reading::bridged(folder.path(), "../etc/passwd").is_none());
}

#[test]
fn an_earlier_conversation_is_offered_and_read_from_where_it_is_taken_up() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&json!({ "id": 3, "method": "session/list", "params": { "cwd": "/work" } }));
    log.got(&json!({ "id": 3, "result": { "sessions": [
        { "sessionId": "old", "cwd": "/work", "title": "Taxes", "updatedAt": "2026-11-02T09:30:00Z" },
        { "sessionId": "new", "cwd": "/work", "title": "Sorting\nthe receipts",
          "updatedAt": "2026-12-09T15:00:00Z" },
        { "sessionId": "bare", "cwd": "/work" },
        { "title": "No id" },
    ] } }));
    let read = reading(&folder);
    let offered: Vec<(&str, &str)> = read
        .live()
        .earlier
        .iter()
        .map(|earlier| (earlier.id.as_str(), earlier.title.as_str()))
        .collect();
    // The newest first, each title one line; one with no time last.
    assert_eq!(
        offered,
        [
            ("new", "Sorting the receipts"),
            ("old", "Taxes"),
            ("bare", "")
        ]
    );

    // What the person says here is the prompt sent; said back by the agent it is not twice.
    log.sent(&prompt(4, json!([{ "type": "text", "text": "Hello" }])));
    let echo = |text: &str| {
        update(json!({ "sessionUpdate": "user_message_chunk",
            "content": { "type": "text", "text": text } }))
    };
    log.got(&echo("Hello"));
    log.got(&chunk("Hi."));
    log.got(&json!({ "id": 4, "result": { "stopReason": "end_turn" } }));

    // Taken up, the earlier one is said again, the person's side too, and gone on with.
    log.note(&json!({ "earlier": { "session": "new" } }));
    log.sent(&json!({ "id": 5, "method": "session/load",
        "params": { "sessionId": "new", "cwd": "/work", "mcpServers": [] } }));
    log.got(&echo("Which receipts "));
    log.got(&echo("are missing?"));
    log.got(&chunk("March and April."));
    log.got(&json!({ "id": 5, "result": {} }));
    log.sent(&prompt(6, json!([{ "type": "text", "text": "Find them" }])));
    log.got(&echo("Find them"));
    log.got(&chunk("Found."));
    assert_eq!(
        reading(&folder).parts(),
        [
            you("Hello"),
            Part::Said {
                text: "Hi.".to_owned()
            },
            did(&["Earlier conversation"]),
            you("Which receipts are missing?"),
            Part::Said {
                text: "March and April.".to_owned()
            },
            you("Find them"),
            Part::Said {
                text: "Found.".to_owned()
            },
        ]
    );
}
