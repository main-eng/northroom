use super::super::{Live, Part, Reading, Takes, Wants};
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
            // What it thought is a step too.
            did(&["ls -la /tmp", "Read notes.md", "Thought"]),
            Part::Said {
                text: "A shot and **notes**.".to_owned()
            },
        ]
    );
    assert_eq!(reading.live(), &Live::default());
}

#[test]
fn provider_specific_and_uncategorized_selections_are_set_by_their_ids() {
    let (folder, mut log) = kept();
    let values = json!([{"value":"default"}, {"value":"plan"}]);
    let options = json!([
        {"id":"agent","type":"select","options":values},
        {"id":"collaboration_mode","category":"collaboration_mode","type":"select","options":values},
        {"id":"","type":"select","options":values},
        {"id":"a b","type":"select","options":values},
        {"id":"a/b","type":"select","options":values}
    ]);
    log.got(&json!({"id":2,"result":{"configOptions":options}}));
    let read = reading(&folder);
    let live = read.live();
    assert_eq!(live.settings.len(), 2);
    for name in ["agent", "collaboration_mode"] {
        let command = format!("/{name} plan");
        let (setting, value) =
            crate::sessions::conversation::commands::sets(live, &command).unwrap();
        assert_eq!((setting.id.as_str(), value), (name, "plan"));
    }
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
            // Neither a switch nor an empty selection gives a value to pick.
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
    assert!(!live.commands[0].input);
    assert!(live.commands[1].input);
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
fn modes_and_config_options_can_be_offered_together() {
    let (folder, mut log) = kept();
    let options = json!([
        {"id":"model", "category":"model", "type":"select", "currentValue":"a", "options":[{"value":"a"}]},
        {"id":"empty", "category":"speed", "type":"select", "currentValue":"", "options":[]}
    ]);
    log.got(&json!({"id":2,"result":{"configOptions":options,"modes":{
        "currentModeId":"plan","availableModes":[{"id":"plan"},{"id":"build"}]
    }}}));
    log.got(&update(
        json!({"sessionUpdate":"config_option_update","configOptions":options}),
    ));
    log.got(&update(
        json!({"sessionUpdate":"current_mode_update","currentModeId":"build"}),
    ));
    let read = reading(&folder);
    let settings = &read.live().settings;
    assert_eq!(settings.len(), 2);
    assert_eq!(settings[0].id, "model");
    assert!(settings[1].mode);
    assert_eq!(settings[1].current, "build");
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
fn a_plain_yes_gives_leave_once_and_no_more() {
    let asks_with = |options: serde_json::Value| {
        let (folder, mut log) = kept();
        log.sent(&prompt(3, json!([{ "type": "text", "text": "Clean up" }])));
        log.got(
            &json!({ "id": 41, "method": "session/request_permission", "params": {
            "sessionId": "theirs",
            "toolCall": { "toolCallId": "t1", "title": "rm -rf old" },
            "options": options } }),
        );
        let reading = reading(&folder);
        let asks = reading.live().asks.first().expect("it asks");
        let Wants::Leave(choices) = &asks.wants else {
            panic!("{:?}", asks.wants);
        };
        let listed: Vec<String> = choices.iter().map(|choice| choice.id.clone()).collect();
        (asks.allowing_once().map(|choice| choice.id.clone()), listed)
    };
    // Wherever the agent puts it among its choices, and it is listed first: the first is
    // the one lit, which Return answers with.
    let (once, listed) = asks_with(json!([
        { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
        { "optionId": "once", "name": "Allow", "kind": "allow_once" },
        { "optionId": "no", "name": "Deny", "kind": "reject_once" },
    ]));
    assert_eq!(once.as_deref(), Some("once"));
    assert_eq!(listed, ["once", "always", "no"]);
    // With no such choice, a yes is leave for nothing: never for always.
    let (none, listed) = asks_with(json!([
        { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
        { "optionId": "no", "name": "Deny", "kind": "reject_once" },
        { "optionId": "odd", "name": "Something else" },
    ]));
    assert_eq!(none, None);
    assert_eq!(listed, ["always", "no", "odd"]);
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
    let Wants::Leave(choices) = &ask_now.wants else {
        panic!("{:?}", ask_now.wants);
    };
    let names: Vec<&str> = choices.iter().map(|choice| choice.name.as_str()).collect();
    assert_eq!(names, ["Yes", "No"]);
    assert_eq!(choices[0].id, "allow-once");
    // What it asks leave for is a step, which the request is about.
    assert_eq!(reading_now.parts(), [you("Clean up"), did(&["rm -rf old"])]);
    assert_eq!(ask_now.step, Some((1, 0)));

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
    log.note(&json!({ "signing-in": "Grok" }));
    log.note(&json!({ "anew": true }));
    log.note(&json!({ "error": { "text": "Authentication required", "code": -32000 } }));
    log.note(&json!({ "ended": 0 }));
    let reading = reading(&folder);
    let [Part::Did { steps }] = reading.parts() else {
        panic!("{:?}", reading.parts());
    };
    assert_eq!(steps.len(), 4);
    assert!(steps[0].contains("Claude Agent"));
    assert_eq!(steps[1], "Signing in with Grok…");
    assert_eq!(steps[3], "Authentication required");
}

#[test]
fn what_was_asked_and_never_answered_is_not_asked_by_the_bridge_started_again() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Clean up" }])));
    log.got(
        &json!({ "id": 41, "method": "session/request_permission", "params": {
        "sessionId": "theirs",
        "toolCall": { "toolCallId": "t1", "title": "rm -rf old" },
        "options": [{ "optionId": "once", "name": "Allow", "kind": "allow_once" }] } }),
    );
    assert_eq!(reading(&folder).live().asks.len(), 1);
    // The bridge ended there, its agent with it; the next one writes to the same log.
    log.note(&json!({ "ended": null }));
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    let reading = reading(&folder);
    assert!(reading.live().asks.is_empty());
    // What was said and done before is still read.
    assert_eq!(reading.parts()[0], you("Clean up"));
}

#[test]
fn a_cleared_conversation_reads_on_under_a_step_that_says_so() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "First" }])));
    log.got(&chunk("Done."));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    log.note(&json!({ "fresh": true }));
    log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
    log.sent(&prompt(
        5,
        json!([{ "type": "text", "text": "Start over" }]),
    ));
    log.got(&json!({ "id": 4, "result": { "sessionId": "theirs-2" } }));
    let reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [
            you("First"),
            Part::Said {
                text: "Done.".to_owned()
            },
            did(&["New conversation"]),
            you("Start over"),
        ]
    );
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

#[test]
fn a_step_holds_what_the_tool_was_given_and_what_came_of_it() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Tidy up" }])));
    // As Claude's adapter says a step: begun with nothing, then named and given, then done.
    log.got(&update(
        json!({ "sessionUpdate": "tool_call", "toolCallId": "t1",
        "title": "Terminal", "kind": "execute", "rawInput": {}, "content": [] }),
    ));
    let mut reading = reading(&folder);
    assert_eq!(reading.holding(1).count(), 0);
    log.got(&update(
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1",
        "title": "ls old", "rawInput": { "command": "ls old", "description": "List" } }),
    ));
    log.got(&update(
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1",
        "status": "completed", "content": [
            { "type": "content", "content": { "type": "text", "text": "```\na.txt\n```" } },
        ] }),
    ));
    log.got(&step("t2", "Edit notes.md"));
    log.got(&update(
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t2",
        "rawInput": { "file_path": "/work/notes.md" }, "content": [
            { "type": "diff", "path": "/work/notes.md",
              "oldText": "Buy paint.\nBlue.\nTwo coats.",
              "newText": "Buy paint.\nOchre.\nWarm.\nTwo coats." },
        ] }),
    ));
    log.got(&step("t3", "Think it over"));
    let (_, seen) = reading.changed_since(0);
    reading.catch_up();
    assert_eq!(
        reading.parts(),
        [
            you("Tidy up"),
            did(&["ls old", "Edit notes.md", "Think it over"])
        ]
    );
    // The steps that hold something, and what each holds; one given nothing holds nothing.
    assert_eq!(reading.holding(1).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(
        reading.held_by(1, 0).as_deref(),
        Some("```\nls old\n```\n\n```\na.txt\n```")
    );
    let edited = reading.held_by(1, 1).expect("held");
    assert!(edited.starts_with("```json\n{\n  \"file_path\": \"/work/notes.md\"\n}\n```"));
    assert!(
        edited.ends_with(
            "`/work/notes.md`\n\n```diff\n Buy paint.\n-Blue.\n+Ochre.\n+Warm.\n Two coats.\n```"
        ),
        "{edited}"
    );
    assert_eq!(reading.held_by(1, 2), None);
    assert_eq!(reading.holding(0).count(), 0);
    // The part was changed after it was first read, which who has laid it out is told.
    let (changed, told) = reading.changed_since(seen);
    assert_eq!(changed, [1]);
    assert_eq!(reading.changed_since(told).0, [0_usize; 0]);
}

#[test]
fn what_a_request_for_leave_would_do_is_held_by_its_step() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Clean up" }])));
    log.got(&step("t0", "Read notes.md"));
    log.got(&step("t1", "Delete old receipts"));
    log.got(
        &json!({ "id": 41, "method": "session/request_permission", "params": {
        "sessionId": "theirs",
        "toolCall": { "toolCallId": "t1", "title": "Delete old receipts",
            "rawInput": { "command": "rm receipts/2019/*.pdf" } },
        "options": [{ "optionId": "yes", "name": "Allow", "kind": "allow_once" }] } }),
    );
    let reading = reading(&folder);
    let asks = &reading.live().asks[0];
    assert_eq!(asks.step, Some((1, 1)));
    assert_eq!(
        reading.held_by(1, 1).as_deref(),
        Some("```\nrm receipts/2019/*.pdf\n```")
    );
}

#[test]
fn questions_are_read_from_the_form_the_agent_sends_and_the_answers_are_what_was_said() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Paint it" }])));
    let own = json!({ "type": "string", "title": "Other", "description": "Type your own." });
    // As Claude's adapter asks two questions.
    log.got(
        &json!({ "id": 901, "method": "elicitation/create", "params": {
        "sessionId": "theirs", "toolCallId": "t2", "mode": "form",
        "message": "Please answer the following questions.",
        "requestedSchema": { "type": "object", "properties": {
            "question_0": { "type": "string", "title": "Colour",
                "description": "Which colour for the wall?", "oneOf": [
                    { "const": "Blue", "title": "Blue", "description": "Calm" },
                    { "const": "Ochre", "title": "Ochre" },
                ] },
            "question_0_custom": own,
            "question_1": { "type": "array", "title": "Rooms",
                "description": "Which rooms get it?",
                "items": { "anyOf": [{ "const": "Hall", "title": "The hall" }] } },
            "question_1_custom": own,
        } } } }),
    );
    let mut reading = reading(&folder);
    let asks = &reading.live().asks[0];
    assert_eq!(asks.request, json!(901));
    let Wants::Answers(questions) = &asks.wants else {
        panic!("{:?}", asks.wants);
    };
    let [colour, rooms] = questions.as_slice() else {
        panic!("{questions:?}");
    };
    assert_eq!(colour.text, "Which colour for the wall?");
    assert_eq!((colour.field.as_str(), colour.many), ("question_0", false));
    let offered: Vec<(&str, &str)> = colour
        .picks
        .iter()
        .map(|pick| (pick.name.as_str(), pick.about.as_str()))
        .collect();
    assert_eq!(offered, [("Blue", "Calm"), ("Ochre", "")]);
    assert_eq!(colour.picks[1].value, json!("Ochre"));
    let typed = colour.typed.as_ref().expect("its own words");
    assert_eq!(
        (typed.field.as_str(), typed.takes),
        ("question_0_custom", Takes::Words)
    );
    assert!(rooms.many);
    assert_eq!(rooms.picks[0].name, "The hall");
    assert_eq!(rooms.picks[0].value, json!("Hall"));

    // Answered, they are asked no longer, and the answers are what the person said.
    log.sent(
        &json!({ "id": 901, "result": { "action": "accept", "content": {
        "question_0": "Ochre", "question_1": ["Hall"], "question_1_custom": "Attic" } } }),
    );
    reading.catch_up();
    assert!(reading.live().asks.is_empty());
    assert_eq!(
        reading.parts(),
        [you("Paint it"), you("Ochre\nHall\nAttic")]
    );
}

#[test]
fn a_form_of_any_fields_is_questions_and_one_alone_is_asked_by_what_the_form_says() {
    let asked = |fields: Value| {
        let (folder, mut log) = kept();
        log.got(
            &json!({ "id": 7, "method": "elicitation/create", "params": {
            "mode": "form", "message": "Deploy now?",
            "requestedSchema": { "type": "object", "properties": fields } } }),
        );
        let reading = reading(&folder);
        let Wants::Answers(questions) = reading.live().asks[0].wants.clone() else {
            panic!("questions");
        };
        questions
    };
    // One field with no words of its own is asked as the form is.
    let alone = asked(json!({ "sure": { "type": "boolean" } }));
    assert_eq!(alone[0].text, "Deploy now?");
    let offered: Vec<_> = alone[0]
        .picks
        .iter()
        .map(|pick| (&pick.name, &pick.value))
        .collect();
    assert_eq!(
        offered,
        [
            (&"Yes".to_owned(), &json!(true)),
            (&"No".to_owned(), &json!(false))
        ]
    );
    assert_eq!(alone[0].typed, None);
    // Words, a number, bare answers; and what can be answered neither way is left out.
    let several = asked(json!({
        "name": { "type": "string", "title": "Your name" },
        "count": { "type": "integer" },
        "size": { "type": "string", "enum": ["S", "M"] },
        "shape": { "type": "object" },
    }));
    let fields: Vec<&str> = several.iter().map(|asked| asked.field.as_str()).collect();
    assert_eq!(fields, ["count", "name", "size"]);
    let takes = |asked: usize| several[asked].typed.as_ref().map(|typed| typed.takes);
    assert_eq!(takes(0), Some(Takes::Whole));
    assert_eq!(several[1].text, "Your name");
    assert_eq!(takes(1), Some(Takes::Words));
    assert_eq!(several[2].picks[1].name, "M");
    // A form that sends the person to an address asks nothing here.
    let (folder, mut log) = kept();
    log.got(&json!({ "id": 8, "method": "elicitation/create",
        "params": { "mode": "url", "url": "https://x.example", "message": "Sign in" } }));
    assert!(reading(&folder).live().asks.is_empty());
}

#[test]
fn what_the_agent_lists_as_to_do_is_one_part_ticked_off_as_it_goes() {
    let (folder, mut log) = kept();
    let list = |first: &str, second: &str| {
        update(json!({ "sessionUpdate": "plan", "entries": [
            { "content": "Pick the\npaint", "priority": "high", "status": first },
            { "content": "Paint the wall", "priority": "low", "status": second },
        ] }))
    };
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Paint it" }])));
    log.got(&list("in_progress", "pending"));
    log.got(&chunk("On it."));
    let mut reading = reading(&folder);
    let listed = |text: &str| Part::Said {
        text: text.to_owned(),
    };
    // What it says after is not added to the list.
    assert_eq!(
        reading.parts(),
        [
            you("Paint it"),
            listed("- [ ] **Pick the paint**\n- [ ] Paint the wall"),
            listed("On it."),
        ]
    );
    let (_, seen) = reading.changed_since(0);
    log.got(&list("completed", "in_progress"));
    reading.catch_up();
    assert_eq!(
        reading.parts()[1],
        listed("- [x] Pick the paint\n- [ ] **Paint the wall**")
    );
    assert_eq!(reading.parts().len(), 3);
    assert_eq!(reading.changed_since(seen).0, [1]);
    // The next turn's list is its own.
    log.sent(&prompt(
        4,
        json!([{ "type": "text", "text": "And the door" }]),
    ));
    log.got(&list("pending", "pending"));
    reading.catch_up();
    assert_eq!(reading.parts().len(), 5);
}

#[test]
fn thinking_is_a_step_that_holds_the_thoughts_and_a_full_context_is_said_once() {
    let (folder, mut log) = kept();
    let thought = |text: &str| {
        update(json!({ "sessionUpdate": "agent_thought_chunk",
            "content": { "type": "text", "text": text } }))
    };
    let used =
        |used: u64| update(json!({ "sessionUpdate": "usage_update", "used": used, "size": 1000 }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Paint it" }])));
    log.got(&thought("North-facing. "));
    log.got(&thought("Warm suits it."));
    log.got(&used(400));
    log.got(&chunk("Ochre."));
    log.got(&thought("Or not."));
    log.got(&used(850));
    log.got(&used(870));
    log.got(&used(910));
    log.got(&used(300));
    log.got(&used(805));
    let reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [
            you("Paint it"),
            did(&["Thought"]),
            Part::Said {
                text: "Ochre.".to_owned()
            },
            did(&[
                "Thought",
                "Context 85% full",
                "Context 91% full",
                "Context 80% full"
            ]),
        ]
    );
    assert_eq!(
        reading.held_by(1, 0).as_deref(),
        Some("North-facing. Warm suits it.")
    );
    assert_eq!(reading.held_by(3, 0).as_deref(), Some("Or not."));
}
