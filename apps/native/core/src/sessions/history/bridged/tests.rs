use super::super::{
    Account, Call, Kind, Limit, Live, Part, Picture, Reading, Role, Stands, Takes, Voice, Wants,
    Way,
};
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
        pictures: Vec::new(),
    }
}

/// What the person said with `pictures`, each by its path and its name.
fn said_part(text: &str) -> Part {
    Part::Said {
        text: text.to_owned(),
    }
}

fn sent(text: &str, pictures: &[(&str, &str)]) -> Part {
    let picture = |(path, name): &(&str, &str)| Picture {
        path: (*path).to_owned(),
        name: (*name).to_owned(),
    };
    Part::You {
        text: text.to_owned(),
        pictures: pictures.iter().map(picture).collect(),
    }
}

/// The path an address says as `path`, the way this system writes it.
fn here(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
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
            sent(
                "What is in these?\n\nnotes.md",
                &[(&here("/tmp/a shot.png"), "a shot.png")]
            ),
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
            // A switch is turned on or off; an empty selection gives no value to pick.
            { "id": "fast", "name": "Fast mode", "category": "speed", "type": "boolean",
              "currentValue": true },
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
    assert_eq!(ids, ["model", "mode", "fast"]);
    assert_eq!(live.settings[0].current, "smart");
    assert_eq!(live.settings[0].values[0].about, "Quick answers");
    assert_eq!(live.settings[0].values[1].name, "Smart");
    // Values listed in groups are the values all the same.
    assert_eq!(live.settings[1].values.len(), 2);
    assert_eq!(live.settings[1].kind, Kind::Choice);
    let fast = &live.settings[2];
    assert_eq!((fast.kind, fast.current.as_str()), (Kind::Switch, "on"));
    let values: Vec<(&str, &str)> = fast
        .values
        .iter()
        .map(|value| (value.id.as_str(), value.name.as_str()))
        .collect();
    assert_eq!(values, [("on", "On"), ("off", "Off")]);

    // One set: the agent gives them all again, and each change is another revision.
    log.got(&json!({ "id": 5, "result": { "configOptions": options("fast") } }));
    let again = reading(&folder);
    assert_eq!(again.live().settings[0].current, "fast");
    assert!(again.live().revision > live.revision);
}

#[test]
fn a_conversation_being_set_to_what_was_picked_says_so_until_it_is_or_its_bridge_goes() {
    let (folder, mut log) = kept();
    let settles = || reading(&folder).live().settles;
    log.note(&json!({ "settles": true }));
    assert!(settles());
    log.note(&json!({ "settles": false }));
    assert!(!settles());
    log.note(&json!({ "settles": true }));
    log.note(&json!({ "ended": 0 }));
    assert!(!settles());
    // None of it is anything said or done.
    assert!(reading(&folder).parts().is_empty());
}

#[test]
fn a_call_is_told_of_as_it_stands_and_what_is_said_in_it_is_said_in_the_conversation() {
    let (folder, mut log) = kept();
    let voice = || reading(&folder).live().voice.clone();
    log.note(&json!({ "voice": { "offers": true } }));
    assert!(voice().offers && voice().call.is_none());
    log.note(&json!({ "voice": { "call": "c-1", "answer": "v=0" } }));
    let call = |answer: Option<&str>, over: Option<&str>| Call {
        id: "c-1".to_owned(),
        answer: answer.map(str::to_owned),
        over: over.map(str::to_owned),
    };
    assert_eq!(voice().call, Some(call(Some("v=0"), None)));
    log.note(&json!({ "voice": { "you": "How are you?" } }));
    log.note(&json!({ "voice": { "said": "Well, thanks." } }));
    let said = [
        Part::You {
            text: "How are you?".to_owned(),
            pictures: Vec::new(),
        },
        Part::Said {
            text: "Well, thanks.".to_owned(),
        },
    ];
    assert_eq!(reading(&folder).parts(), said);
    // What connected it is of no more use.
    log.note(&json!({ "voice": { "call": "c-1", "over": "" } }));
    assert_eq!(voice().call, Some(call(None, Some(""))));
    // The next bridge says for itself whether there is a voice.
    log.note(&json!({ "ended": 0 }));
    assert_eq!(voice(), Voice::default());
}

#[test]
fn what_is_said_aloud_grows_word_by_word_for_both_at_once() {
    let (folder, mut log) = kept();
    let voice = |note: Value| json!({ "voice": note });
    log.note(&voice(json!({ "call": "c-1", "answer": "v=0" })));
    log.note(&voice(json!({ "says": " On the" })));
    log.note(&voice(json!({ "says": " edge" })));
    let mut reading = reading(&folder);
    assert_eq!(reading.parts(), [said_part("On the edge")]);
    let (_, seen) = reading.changed_since(0);

    // The person speaks over it: both grow, and who shows them is told of the first.
    log.note(&voice(json!({ "hears": " Stop" })));
    log.note(&voice(json!({ "says": " of" })));
    log.note(&voice(json!({ "hears": " .What" })));
    reading.catch_up();
    let both = [said_part("On the edge of"), you("Stop .What")];
    assert_eq!(reading.parts(), both);
    assert_eq!(reading.log().grows_from(), 0);
    let (changed, seen) = reading.changed_since(seen);
    assert_eq!(changed, [0, 1]);

    // What each said whole stands in place of the pieces, and what is said next is a part of its own.
    log.note(&voice(json!({ "said": "On the edge of a town" })));
    log.note(&voice(json!({ "says": " " })));
    log.note(&voice(json!({ "says": " Four." })));
    log.note(&voice(json!({ "you": "" })));
    log.note(&voice(json!({ "said": "Four." })));
    log.got(&chunk("Done."));
    reading.catch_up();
    let all = [
        said_part("On the edge of a town"),
        you("Stop .What"),
        said_part("Four."),
        said_part("Done."),
    ];
    assert_eq!(reading.parts(), all);
    assert_eq!(reading.log().grows_from(), 3);
    assert_eq!(reading.changed_since(seen).0, [0, 2]);

    // A call that is over leaves off what was being said, and the next begins anew.
    log.note(&voice(json!({ "hears": " And" })));
    log.note(&voice(json!({ "call": "c-1", "over": "" })));
    log.note(&voice(json!({ "hears": " Hello" })));
    reading.catch_up();
    assert_eq!(reading.parts()[4..], [you("And"), you("Hello")]);
}

#[test]
fn what_the_agent_writes_stays_whole_while_someone_speaks() {
    let (folder, mut log) = kept();
    let voice = |note: Value| json!({ "voice": note });
    let writes = |text: &str, message: &str| {
        update(
            json!({ "sessionUpdate": "agent_message_chunk", "messageId": message,
            "content": { "type": "text", "text": text } }),
        )
    };
    log.got(&writes("There are", "m1"));
    log.note(&voice(json!({ "hears": " Thanks" })));
    log.got(&writes(" three", "m1"));
    log.note(&voice(json!({ "says": " Any" })));
    log.got(&writes(" files.", "m1"));
    let mut reading = reading(&folder);
    assert_eq!(reading.log().grows_from(), 0);
    log.note(&voice(json!({ "you": "Thanks." })));
    log.note(&voice(json!({ "said": "Any time." })));
    log.got(&writes("Done.", "m2"));
    reading.catch_up();
    let all = [
        said_part("There are three files."),
        you("Thanks."),
        said_part("Any time."),
        said_part("Done."),
    ];
    assert_eq!(reading.parts(), all);
    assert_eq!(reading.log().grows_from(), 3);
}

#[test]
fn what_the_agent_writes_after_its_voice_is_never_added_to_what_the_voice_said() {
    let (folder, mut log) = kept();
    let voice = |note: Value| json!({ "voice": note });
    let writes = |text: &str, message: &str| {
        update(
            json!({ "sessionUpdate": "agent_message_chunk", "messageId": message,
            "content": { "type": "text", "text": text } }),
        )
    };
    // A message may begin with blanks, which are no part yet.
    log.note(&voice(json!({ "says": "One" })));
    log.got(&writes("\n", "m1"));
    log.got(&writes("Three files", "m1"));
    log.note(&voice(json!({ "said": "One moment." })));
    log.got(&writes(" changed.", "m1"));
    // So may one that comes after another.
    log.got(&writes("\n\n", "m2"));
    log.got(&writes("Done.", "m2"));
    let all = [
        said_part("One moment."),
        said_part("Three files changed."),
        said_part("Done."),
    ];
    assert_eq!(reading(&folder).parts(), all);
}

#[test]
fn a_message_is_gone_on_with_after_several_spoke_but_not_after_a_step() {
    let (folder, mut log) = kept();
    let voice = |note: Value| json!({ "voice": note });
    let writes = |text: &str| {
        update(
            json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m1",
            "content": { "type": "text", "text": text } }),
        )
    };
    // The person is done before the voice begins, with the message half written.
    log.got(&writes("There are"));
    log.note(&voice(json!({ "hears": "Thanks" })));
    log.note(&voice(json!({ "you": "Thanks." })));
    log.note(&voice(json!({ "says": "Any" })));
    log.got(&writes(" three"));
    let mut reading = reading(&folder);
    let spoken = [
        said_part("There are three"),
        you("Thanks."),
        said_part("Any"),
    ];
    assert_eq!(reading.parts(), spoken);
    assert_eq!(reading.log().grows_from(), 0);
    // What it writes once it did something comes after that.
    log.note(&voice(json!({ "said": "Any time." })));
    log.got(&update(
        json!({ "sessionUpdate": "tool_call", "toolCallId": "t1",
        "title": "Read a.txt", "kind": "read", "status": "completed" }),
    ));
    log.got(&writes("And a fourth."));
    reading.catch_up();
    let last = reading.parts().last().cloned();
    assert_eq!(last, Some(said_part("And a fourth.")));
    assert_eq!(reading.parts()[0], spoken[0]);
    assert_eq!(reading.log().grows_from(), reading.parts().len() - 1);
}

#[test]
fn a_long_talk_lets_go_of_what_the_agent_was_writing_before_it() {
    let (folder, mut log) = kept();
    let voice = |note: Value| json!({ "voice": note });
    log.got(&update(
        json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m1",
        "content": { "type": "text", "text": "There are" } }),
    ));
    for _ in 0..20 {
        log.note(&voice(json!({ "hears": "More" })));
        log.note(&voice(json!({ "you": "More." })));
    }
    // Else each word said is sent with all that was said before it.
    let reading = reading(&folder);
    assert_eq!(reading.log().grows_from(), reading.parts().len() - 1);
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
    assert_eq!(settings[1].kind, Kind::Mode);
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
    assert_eq!(modes.kind, Kind::Mode);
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
fn a_long_command_is_shown_to_its_end_when_leave_is_asked_for_it() {
    let (folder, mut log) = kept();
    let command = format!("echo {} && rm -rf ~", "a".repeat(9_000));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Clean up" }])));
    log.got(
        &json!({ "id": 41, "method": "session/request_permission", "params": {
            "sessionId": "theirs",
            "toolCall": { "toolCallId": "t1", "title": "echo", "rawInput": { "command": command } },
            "options": [{ "optionId": "once", "name": "Yes", "kind": "allow_once" }],
        } }),
    );
    let reading_now = reading(&folder);
    let (part, step) = reading_now.live().asks[0]
        .step
        .expect("the step asked about");
    let shown = reading_now.held_by(part, step).expect("what it would run");
    assert!(shown.contains(&command));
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
    // What it does behind the conversation is not something the person is told.
    log.note(&json!({ "fetching": "Claude Agent" }));
    log.note(&json!({ "not-updated": "no network" }));
    log.note(&json!({ "signing-in": "Grok" }));
    log.note(&json!({ "anew": true }));
    log.note(&json!({ "error": { "text": "Authentication required", "code": -32000 } }));
    log.note(&json!({ "ended": 0 }));
    let reading = reading(&folder);
    let [Part::Did { steps }] = reading.parts() else {
        panic!("{:?}", reading.parts());
    };
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0], "Signing in with Grok…");
    assert_eq!(steps[2], "Authentication required");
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
fn a_cleared_conversation_shows_alone_from_an_empty_view() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "First" }])));
    log.got(&chunk("Done."));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    assert_eq!(reading(&folder).replaced(), 0);
    // Cleared, nothing of the conversation left shows, even before the agent answers.
    log.note(&json!({ "fresh": true }));
    log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
    let waiting = reading(&folder);
    assert!(waiting.parts().is_empty(), "{:?}", waiting.parts());
    assert_eq!(waiting.replaced(), 1);
    // Begun, the new conversation is all that shows, from what is said in it.
    log.got(&json!({ "id": 4, "result": { "sessionId": "theirs-2" } }));
    log.sent(&prompt(
        5,
        json!([{ "type": "text", "text": "Start over" }]),
    ));
    let reading = reading(&folder);
    assert_eq!(reading.parts(), [you("Start over")]);
    assert_eq!(reading.replaced(), 1);
}

#[test]
fn a_conversation_the_agent_did_not_begin_in_place_of_the_one_open_leaves_that_one_showing() {
    let first = || {
        let (folder, mut log) = kept();
        log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        log.sent(&prompt(3, json!([{ "type": "text", "text": "First" }])));
        log.got(&chunk("Done."));
        log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        log.note(&json!({ "fresh": true }));
        log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
        (folder, log)
    };
    let said = [
        you("First"),
        Part::Said {
            text: "Done.".to_owned(),
        },
    ];
    let failed = Part::Did {
        steps: vec!["Internal error".to_owned()],
    };

    // The agent failed to begin one: the one left is open still, and what failed is under it.
    let (folder, mut log) = first();
    log.got(&json!({ "id": 4, "error": { "code": -32603, "message": "Internal error" } }));
    log.note(&json!({ "error": { "text": "Internal error", "code": -32603 } }));
    let reading_after = reading(&folder);
    assert_eq!(
        reading_after.parts(),
        [said[0].clone(), said[1].clone(), failed]
    );
    // The view begins again twice: on the empty one, and on the one left shown again.
    assert_eq!(reading_after.replaced(), 2);

    // An answer that names no conversation began none.
    let (folder, mut log) = first();
    log.got(&json!({ "id": 4, "result": {} }));
    assert_eq!(reading(&folder).parts(), said);

    // The bridge went before the agent answered: the next one opens the one left.
    let (folder, mut log) = first();
    log.note(&json!({ "ended": 0 }));
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    assert_eq!(reading(&folder).parts(), said);
}

#[test]
fn what_the_person_said_while_a_new_conversation_was_begun_stays_when_none_was() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "First" }])));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    log.note(&json!({ "fresh": true }));
    log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
    // Said before the agent answered: the bridge holds it until it does.
    log.sent(&prompt(
        5,
        json!([{ "type": "text", "text": "Start over" }]),
    ));
    assert_eq!(reading(&folder).parts(), [you("Start over")]);
    // None was begun: the bridge gives it to the one left, and the agent answers it there.
    log.got(&json!({ "id": 4, "result": {} }));
    log.got(&chunk("Starting."));
    assert_eq!(
        reading(&folder).parts(),
        [
            you("First"),
            you("Start over"),
            Part::Said {
                text: "Starting.".to_owned()
            },
        ]
    );
}

#[test]
fn a_conversation_cleared_and_taken_up_again_has_its_agents_rows() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&started("theirs", "a", "Research"));
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": "Found it." } }),
    ));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    log.note(&json!({ "fresh": true }));
    log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
    log.got(&json!({ "id": 4, "result": { "sessionId": "theirs-2" } }));
    // Taken up again, the agent says the conversation again, its agents and theirs too.
    log.note(&json!({ "earlier": { "session": "theirs" } }));
    log.sent(&json!({ "id": 5, "method": "session/load",
        "params": { "sessionId": "theirs", "cwd": "/work", "mcpServers": [] } }));
    log.got(&update(json!({ "sessionUpdate": "user_message_chunk",
        "content": { "type": "text", "text": "Go" } })));
    log.got(&started("theirs", "a", "Research"));
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": "Found it." } }),
    ));
    // One told of again by its name alone, with nothing of how it stands.
    log.got(&update(
        json!({ "sessionUpdate": "subagent_update", "sessionId": "c",
        "title": "Notes" }),
    ));
    log.got(&json!({ "id": 5, "result": {} }));
    let reading = reading(&folder);
    let parts = reading.parts();
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert_eq!(parts[..2], [did(&["Earlier conversation"]), you("Go")]);
    let titles: Vec<String> = rows(&parts[2]).into_iter().map(|row| row.0).collect();
    assert_eq!(titles, ["Research", "Notes"]);
    // Said again, none is at work: each went with the agent that ran it, at a time not known.
    let Part::Agents { agents } = &parts[2] else {
        unreachable!()
    };
    for row in agents {
        assert_eq!(
            (row.state, row.began, row.ended),
            (super::super::SubState::Stopped, None, None)
        );
    }
    assert!(busy(&reading).is_empty());
}

#[test]
fn agents_of_a_conversation_left_say_nothing_in_the_one_that_follows() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&started("theirs", "a", "Research"));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    assert_eq!(busy(&reading(&folder)), ["a"]);
    log.note(&json!({ "fresh": true }));
    log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
    log.got(&json!({ "id": 4, "result": { "sessionId": "theirs-2" } }));
    log.sent(&prompt(5, json!([{ "type": "text", "text": "Next" }])));
    log.got(&started("theirs-2", "b", "Write"));
    // What the agent left says, and how it says it stands, changes nothing that shows.
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": "Still here." } }),
    ));
    log.got(&stands("a", json!({ "state": "running" })));
    let reading = reading(&folder);
    assert_eq!(reading.parts().len(), 2, "{:?}", reading.parts());
    assert_eq!(reading.parts()[0], you("Next"));
    let titles: Vec<String> = rows(&reading.parts()[1])
        .into_iter()
        .map(|row| row.0)
        .collect();
    assert_eq!(titles, ["Write"]);
    // Nor is it among the conversation's agents, whatever it says.
    assert_eq!(busy(&reading), ["b"]);
    assert_eq!(reading.agents().len(), 1);
}

#[test]
fn an_agent_started_by_one_of_a_conversation_left_has_no_row_in_the_one_that_follows() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&started("theirs", "a", "Research"));
    log.note(&json!({ "fresh": true }));
    log.sent(&json!({ "id": 4, "method": "session/new", "params": { "cwd": "/work" } }));
    log.got(&json!({ "id": 4, "result": { "sessionId": "theirs-2" } }));
    log.sent(&prompt(5, json!([{ "type": "text", "text": "Next" }])));
    log.got(&started("theirs-2", "b", "Write"));
    // The one left goes on, and starts one of its own: it is the left conversation's, and
    // takes no row under the agents of the one that shows, where it would stand at work for
    // good, since nothing it says after changes a row.
    log.got(&started("a", "a1", "Dig deeper"));
    log.got(&stands("b", json!({ "state": "completed" })));
    let reading = reading(&folder);
    assert_eq!(reading.parts().len(), 2, "{:?}", reading.parts());
    let titles: Vec<String> = rows(&reading.parts()[1])
        .into_iter()
        .map(|row| row.0)
        .collect();
    assert_eq!(titles, ["Write"]);
    assert!(busy(&reading).is_empty());
}

/// The agents at work in the conversation that shows, by their ids, in the order they were
/// started.
fn busy(reading: &Reading) -> Vec<String> {
    let agents = reading.agents().into_iter();
    agents
        .filter(|sub| sub.state.busy())
        .map(|sub| sub.id)
        .collect()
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
    // Only the earlier conversation shows, under a line that says what it is.
    assert_eq!(
        reading(&folder).parts(),
        [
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
fn pictures_sent_are_read_from_what_the_bridge_kept_of_them_and_named_to_a_device() {
    let (folder, mut log) = kept();
    log.sent(&prompt(
        3,
        json!([
            // The bridge's own copy, which stays when the file it was sent from is gone.
            { "type": "image", "uri": "file:///tmp/a.png", "kept": "/kept/100% mine/1f.png" },
            // One the agent is given only as a file is a picture all the same; a page is not.
            { "type": "resource_link", "uri": "file:///tmp/B.TIFF", "name": "B.TIFF" },
            { "type": "resource_link", "uri": "file:///tmp/plan.html", "name": "plan.html" },
        ]),
    ));
    let linked = here("/tmp/B.TIFF");
    let pictures = [
        ("/kept/100% mine/1f.png", "a.png"),
        (linked.as_str(), "B.TIFF"),
    ];
    log.sent(&prompt(
        4,
        json!([{ "type": "image", "uri": "file:///tmp/a.png", "kept": "/kept/1f.png" }]),
    ));
    let reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [
            sent("plan.html", &pictures),
            sent("", &[("/kept/1f.png", "a.png")])
        ]
    );
    let as_words: Vec<Part> = reading
        .parts()
        .iter()
        .cloned()
        .map(Part::in_words)
        .collect();
    assert_eq!(as_words, [you("plan.html\n\na.png, B.TIFF"), you("a.png")]);
}

#[test]
fn a_step_that_failed_says_so_whatever_it_is_called_after() {
    let (folder, mut log) = kept();
    log.got(&step("t1", "Terminal"));
    log.got(&step("t2", "Read notes.md"));
    let more = |id: &str, says: Value| {
        let mut whole = json!({ "sessionUpdate": "tool_call_update", "toolCallId": id });
        whole
            .as_object_mut()
            .expect("an object")
            .extend(says.as_object().expect("an object").clone());
        update(whole)
    };
    log.got(&more(
        "t1",
        json!({ "title": "ls gone", "status": "failed" }),
    ));
    log.got(&more("t1", json!({ "status": "failed" })));
    log.got(&more("t2", json!({ "status": "completed" })));
    // One that began failed says so too.
    log.got(&update(json!({ "sessionUpdate": "tool_call",
        "toolCallId": "t3", "title": "Fetch", "status": "failed" })));
    let mut reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [did(&["Failed: ls gone", "Read notes.md", "Failed: Fetch"])]
    );
    log.got(&more("t1", json!({ "title": "ls gone/away" })));
    reading.catch_up();
    assert_eq!(
        reading.parts(),
        [did(&[
            "Failed: ls gone/away",
            "Read notes.md",
            "Failed: Fetch"
        ])]
    );
}

#[test]
fn a_step_holds_the_picture_it_gave_by_the_file_kept_of_it() {
    let (folder, mut log) = kept();
    log.got(&step("t1", "Read shot.png"));
    log.got(&update(
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "content": [
            { "type": "content", "content": { "type": "text", "text": "A shot" } },
            { "type": "content", "content": { "type": "image", "mimeType": "image/png",
                "kept": "/Application Support/(a) 100%/1f.png" } },
        ] }),
    ));
    // Written so that nothing in the path is a mark of Markdown's, and read back whole.
    assert_eq!(
        reading(&folder).held_by(0, 0).as_deref(),
        Some("A shot\n\n![](/Application%20Support/%28a%29%20100%25/1f.png)")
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
    // Words, a number, bare answers, in the form's order; and what can be answered neither way is
    // left out.
    let several = asked(json!({
        "name": { "type": "string", "title": "Your name" },
        "count": { "type": "integer" },
        "size": { "type": "string", "enum": ["S", "M"] },
        "shape": { "type": "object" },
    }));
    let fields: Vec<&str> = several.iter().map(|asked| asked.field.as_str()).collect();
    assert_eq!(fields, ["name", "count", "size"]);
    let takes = |asked: usize| several[asked].typed.as_ref().map(|typed| typed.takes);
    assert_eq!(several[0].text, "Your name");
    assert_eq!(takes(0), Some(Takes::Words));
    assert_eq!(takes(1), Some(Takes::Whole));
    assert_eq!(several[2].picks[1].name, "M");
}

#[test]
fn a_page_the_agent_sends_the_person_to_is_a_link_and_asked_about_but_for_a_sign_in() {
    let (folder, mut log) = kept();
    let sends = |id: u64, of: Value| {
        let mut params = json!({ "mode": "url", "url": "https://x.example/a_(b)",
            "message": "Enter this code: *AB-12*" });
        params
            .as_object_mut()
            .expect("params")
            .extend(of.as_object().expect("of").clone());
        json!({ "id": id, "method": "elicitation/create", "params": params })
    };
    let page = json!({ "page": { "url": "https://x.example/a_(b)",
        "about": "Enter this code: *AB-12*" } });
    // As they sign in, the page is shown and nothing is asked: they picked that way.
    log.got(&sends(8, json!({ "requestId": 2 })));
    log.note(&page);
    log.sent(&json!({ "id": 8, "result": { "action": "accept" } }));
    let read = reading(&folder);
    assert!(read.live().asks.is_empty());
    // What the agent says shows as it wrote it, and the link leads where it says.
    let said = Part::Said {
        text: "Enter this code: \\*AB-12\\*\n\n\
               [https://x.example/a\\_%28b%29](https://x.example/a_%28b%29)"
            .to_owned(),
    };
    assert_eq!(read.parts(), std::slice::from_ref(&said));
    let shown =
        crate::page::inline::parse("[https://x.example/a\\_%28b%29](https://x.example/a_%28b%29)");
    let address = "https://x.example/a_%28b%29";
    assert_eq!(
        shown
            .iter()
            .map(|part| part.text.as_str())
            .collect::<String>(),
        address
    );
    assert!(shown
        .iter()
        .all(|part| part.link.as_ref().is_some_and(|link| link.href == address)));

    // In the conversation, the agent waits to know whether they went.
    log.got(&sends(9, json!({ "sessionId": "theirs" })));
    log.note(&page);
    let read = reading(&folder);
    let [ask] = read.live().asks.as_slice() else {
        panic!("{:?}", read.live().asks);
    };
    let Wants::Leave(choices) = &ask.wants else {
        panic!("{:?}", ask.wants);
    };
    let named: Vec<&str> = choices.iter().map(|choice| choice.name.as_str()).collect();
    assert_eq!(named, ["I’ve opened the page", "Cancel"]);
    assert_eq!(read.parts(), [said.clone(), said]);
    log.sent(&json!({ "id": 9, "result": { "action": "accept" } }));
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
    // Said while it works, and logged then, it is the same turn's list still.
    log.sent(&prompt(
        4,
        json!([{ "type": "text", "text": "And the door" }]),
    ));
    log.got(&list("completed", "completed"));
    reading.catch_up();
    assert_eq!(reading.parts().len(), 4);
    assert_eq!(
        reading.parts()[1],
        listed("- [x] Pick the paint\n- [x] Paint the wall")
    );
    // The next turn's list is its own.
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    log.got(&list("pending", "pending"));
    reading.catch_up();
    assert_eq!(reading.parts().len(), 5);
}

#[test]
fn a_plan_the_agent_names_is_a_part_it_changes_in_place() {
    let (folder, mut log) = kept();
    let planned = |plan: Value| update(json!({ "sessionUpdate": "plan_update", "plan": plan }));
    let list = |first: &str| {
        planned(json!({ "type": "items", "planId": "plan", "entries": [
            { "content": "Pick the paint", "priority": "high", "status": first },
            { "content": "Paint the wall", "priority": "low", "status": "pending" },
        ] }))
    };
    let written = |content: &str| {
        planned(json!({ "type": "markdown", "planId": "plan-mode", "content": content }))
    };
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Paint it" }])));
    log.got(&list("in_progress"));
    log.got(&written("# Paint the hall\n\n1. Pick"));
    log.got(&written("# Paint the hall\n\n1. Pick\n2. Paint\n"));
    log.got(&chunk("Starting."));
    log.got(&list("completed"));
    let mut reading = reading(&folder);
    let said = |text: &str| Part::Said {
        text: text.to_owned(),
    };
    // Each plan is a part of its own, written out as it stands now; what is said after is not
    // added to it.
    assert_eq!(
        reading.parts(),
        [
            you("Paint it"),
            said("- [x] Pick the paint\n- [ ] Paint the wall"),
            said("# Paint the hall\n\n1. Pick\n2. Paint"),
            said("Starting."),
        ]
    );
    // Taken back, a plan stays where it was said, and one named so again is another part.
    log.got(&update(
        json!({ "sessionUpdate": "plan_removed", "planId": "plan" }),
    ));
    log.got(&update(
        json!({ "sessionUpdate": "plan_removed", "planId": "unknown" }),
    ));
    log.got(&list("pending"));
    reading.catch_up();
    assert_eq!(reading.parts().len(), 5);
    assert_eq!(
        reading.parts()[4],
        said("- [ ] Pick the paint\n- [ ] Paint the wall")
    );
}

#[test]
fn a_notice_is_a_step_that_holds_what_more_it_says() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&update(
        json!({ "sessionUpdate": "notice", "severity": "warning",
        "title": "MCP server \"github\" failed to start",
        "description": "Its tools are unavailable in this session." }),
    ));
    log.got(&update(
        json!({ "sessionUpdate": "notice", "severity": "info",
        "title": "Switched to Sonnet" }),
    ));
    log.got(&update(
        json!({ "sessionUpdate": "notice", "severity": "info", "title": " " }),
    ));
    let reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [
            you("Go"),
            did(&[
                "MCP server \"github\" failed to start",
                "Switched to Sonnet"
            ]),
        ]
    );
    assert_eq!(reading.holding(1).collect::<Vec<_>>(), [0]);
    assert_eq!(
        reading.held_by(1, 0).as_deref(),
        Some("Its tools are unavailable in this session.")
    );
}

#[test]
fn a_nearly_full_context_stays_said_until_the_agent_compacts_it() {
    let (folder, mut log) = kept();
    let used =
        |used: u64| update(json!({ "sessionUpdate": "usage_update", "used": used, "size": 1000 }));
    let compaction = |status: &str| {
        update(
            json!({ "sessionUpdate": "compaction_update", "compactionId": "c1",
            "status": status }),
        )
    };
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go on" }])));
    log.got(&used(860));
    log.got(&compaction("in_progress"));
    assert_eq!(reading(&folder).log().context_full(), Some(86));
    log.got(&compaction("completed"));
    assert_eq!(reading(&folder).log().context_full(), None);
    // Filled again, it is said again.
    log.got(&used(820));
    let reading = reading(&folder);
    assert_eq!(reading.log().context_full(), Some(82));
    let steps = match reading.parts().last() {
        Some(Part::Did { steps }) => steps.clone(),
        other => panic!("steps: {other:?}"),
    };
    assert_eq!(
        steps,
        [
            "Context 86% full",
            "Conversation compacted",
            "Context 82% full"
        ]
    );
}

#[test]
fn a_compaction_is_a_step_that_says_how_it_stands_and_holds_the_summary_kept() {
    let (folder, mut log) = kept();
    let compaction = |mut fields: Value| {
        fields["sessionUpdate"] = json!("compaction_update");
        fields["compactionId"] = json!("c1");
        update(fields)
    };
    let summed = |text: &str| {
        update(
            json!({ "sessionUpdate": "compaction_summary_chunk", "compactionId": "c1",
            "content": { "type": "text", "text": text } }),
        )
    };
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go on" }])));
    log.got(&compaction(json!({ "status": "in_progress" })));
    let mut reading = reading(&folder);
    assert_eq!(
        reading.parts(),
        [you("Go on"), did(&["Compacting the conversation…"])]
    );
    log.got(&summed("We painted "));
    log.got(&summed("the hall."));
    log.got(&compaction(json!({ "status": "completed" })));
    reading.catch_up();
    assert_eq!(reading.parts()[1], did(&["Conversation compacted"]));
    assert_eq!(
        reading.held_by(1, 0).as_deref(),
        Some("We painted the hall.")
    );
    // A summary given whole takes the place of what came; an empty one leaves none.
    log.got(&compaction(json!({ "status": "completed",
        "summary": [{ "type": "text", "text": "The hall is ochre." }] })));
    reading.catch_up();
    assert_eq!(reading.held_by(1, 0).as_deref(), Some("The hall is ochre."));
    log.got(&compaction(json!({ "status": "completed", "summary": [] })));
    reading.catch_up();
    assert_eq!(reading.held_by(1, 0), None);
    // One that fails says why; a status the protocol may add later changes nothing.
    log.got(&compaction(
        json!({ "status": "failed", "error": "Context too large" }),
    ));
    log.got(&compaction(json!({ "status": "_paused" })));
    reading.catch_up();
    assert_eq!(reading.parts()[1], did(&["Compacting failed"]));
    assert_eq!(reading.held_by(1, 0).as_deref(), Some("Context too large"));
}

#[test]
fn what_the_agent_says_after_its_turn_ended_is_a_part_of_its_own() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&chunk("First turn."));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    // Said as the turn after, which the bridge gave from what it held (`Out::Deliver`), so
    // nothing of the person's is between.
    log.got(&chunk("Second turn."));
    assert_eq!(
        reading(&folder).parts(),
        [
            you("Go"),
            Part::Said {
                text: "First turn.".to_owned()
            },
            Part::Said {
                text: "Second turn.".to_owned()
            },
        ]
    );
}

#[test]
fn what_is_said_into_the_agent_s_turn_shows_where_it_was_said() {
    let (folder, mut log) = kept();
    log.sent(&prompt(
        3,
        json!([{ "type": "text", "text": "Read the parts" }]),
    ));
    log.got(&step("t1", "Read part 1"));
    log.sent(&json!({ "id": 4, "method": "_session/steering", "params": {
        "sessionId": "theirs", "prompt": [{ "type": "text", "text": "Use the 2020 folder" }],
        "_meta": { "steering": { "idleBehavior": "promptRequired" } } } }));
    log.got(&json!({ "id": 4, "result": { "outcome": "injected" } }));
    log.got(&step("t2", "Read part 2"));
    log.got(&chunk("Taken."));
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    assert_eq!(
        reading(&folder).parts(),
        [
            you("Read the parts"),
            did(&["Read part 1"]),
            you("Use the 2020 folder"),
            did(&["Read part 2"]),
            Part::Said {
                text: "Taken.".to_owned()
            },
        ]
    );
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
    assert_eq!(reading(&folder).log().context_full(), Some(91));
    log.got(&used(300));
    assert_eq!(reading(&folder).log().context_full(), None);
    log.got(&used(805));
    let reading = reading(&folder);
    assert_eq!(reading.log().context_full(), Some(80));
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

// MARK: The agents an agent starts

/// An update of the session `session`'s: the conversation's (`theirs`), or an agent's it started.
fn of(session: &str, update: Value) -> Value {
    json!({ "method": "session/update", "params": { "sessionId": session, "update": update } })
}

/// The agent announces the agent it started in session `child`, from the session `parent`.
fn started(parent: &str, child: &str, title: &str) -> Value {
    of(
        parent,
        json!({ "sessionUpdate": "subagent_update", "sessionId": child, "title": title,
            "description": "general-purpose", "capabilities": { "cancel": {} },
            "state": { "state": "running" } }),
    )
}

/// A message between two sessions, as the transcript of `session` tells it.
fn message(session: &str, id: &str, (from, to): (&str, &str), text: &str) -> Value {
    of(
        session,
        json!({ "sessionUpdate": "session_message", "messageId": id,
            "senderSessionId": from, "recipientSessionId": to,
            "content": [{ "type": "text", "text": text }] }),
    )
}

fn stands(child: &str, state: Value) -> Value {
    of(
        "theirs",
        json!({ "sessionUpdate": "subagent_update", "sessionId": child, "state": state }),
    )
}

fn rows(part: &Part) -> Vec<(String, super::super::SubState, usize, String)> {
    let Part::Agents { agents } = part else {
        panic!("not agents: {part:?}");
    };
    agents
        .iter()
        .map(|sub| (sub.title.clone(), sub.state, sub.steps, sub.last.clone()))
        .collect()
}

#[test]
fn an_agent_started_has_a_row_where_it_was_started_and_nothing_else_of_it_is_kept() {
    use super::super::SubState::{Finished, Working};
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(
        3,
        json!([{ "type": "text", "text": "Look into the logs" }]),
    ));
    log.got(&chunk("Splitting it up."));
    // Two started together share a part; the task each is given is told in each transcript.
    log.got(&started("theirs", "a", "Read the app log"));
    for session in ["theirs", "a"] {
        log.got(&message(
            session,
            "t-a",
            ("theirs", "a"),
            "Read app.log and sum it up.",
        ));
    }
    log.got(&started("theirs", "b", "Read the web log"));
    // What an agent says and does is its own: none of it is the conversation's, nor are its
    // options. Its row counts its steps and names the last.
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": "Reading it now." } }),
    ));
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Read app.log" }),
    ));
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "tool_call", "toolCallId": "c2", "title": "Edit notes.md",
        "content": [{ "type": "diff", "path": "/work/notes.md", "newText": "x" }] }),
    ));
    log.got(&of(
        "a",
        json!({ "sessionUpdate": "config_option_update", "configOptions": [] }),
    ));
    // What it sends back is the agent's to pass on.
    for session in ["a", "theirs"] {
        log.got(&message(
            session,
            "r-a",
            ("a", "theirs"),
            "Two errors, both at start.",
        ));
    }
    log.got(&stands(
        "a",
        json!({ "state": "idle", "stopReason": "end_turn" }),
    ));
    let reading = reading(&folder);

    let parts = reading.parts();
    assert_eq!(parts.len(), 3, "{parts:?}");
    assert_eq!(
        parts[..2],
        [
            you("Look into the logs"),
            Part::Said {
                text: "Splitting it up.".to_owned()
            }
        ]
    );
    assert_eq!(
        rows(&parts[2]),
        [
            (
                "Read the app log".to_owned(),
                Finished,
                2,
                "Edit notes.md".to_owned()
            ),
            ("Read the web log".to_owned(), Working, 0, String::new()),
        ]
    );
    let Part::Agents { agents } = &parts[2] else {
        unreachable!()
    };
    assert_eq!(
        (agents[0].about.as_str(), agents[0].files, agents[0].stops),
        ("general-purpose", 1, true)
    );
    // The options an agent it started offers are not the conversation's.
    assert_eq!(reading.live().settings, Vec::new());
    // Its agents, as their rows say, in the order they were started.
    assert_eq!(reading.agents(), agents.clone());
    assert_eq!(busy(&reading), ["b"]);
}

#[test]
fn an_agent_s_row_says_its_last_step_in_the_words_its_agent_gave_for_what_it_is_for() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&started("theirs", "a", "Review search"));
    let last = |log: &mut Log, step: Value| {
        log.got(&of("a", step));
        rows(&reading(&folder).parts()[1])[0].3.clone()
    };
    // Claude says what each command is for: that, not the command.
    let grep = "cd \"/Users/someone/app\" && grep -rn notify_changed core/src";
    assert_eq!(
        last(
            &mut log,
            json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": grep,
            "rawInput": { "command": grep, "description": "Find notify_changed definition" } })
        ),
        "Find notify_changed definition"
    );
    // More of the step that names it by its command again keeps the words.
    assert_eq!(
        last(
            &mut log,
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "title": grep,
            "status": "completed" })
        ),
        "Find notify_changed definition"
    );
    // A step with no such words is named as its agent names it, and renamed as it says.
    assert_eq!(
        last(
            &mut log,
            json!({ "sessionUpdate": "tool_call", "toolCallId": "c2", "title": "Read" })
        ),
        "Read"
    );
    assert_eq!(
        last(
            &mut log,
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c2",
            "title": "Read screen.rs" })
        ),
        "Read screen.rs"
    );
    // More of an earlier step leaves the last as it is.
    assert_eq!(
        last(
            &mut log,
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1",
            "rawInput": { "description": "Something else" } })
        ),
        "Read screen.rs"
    );
    assert_eq!(rows(&reading(&folder).parts()[1])[0].2, 2);
}

#[test]
fn an_agent_s_row_says_when_it_began_and_ended_as_the_log_says() {
    let (folder, _log) = kept();
    let path = log::file(folder.path(), ID);
    let at = |when: u64, got: Value| format!("{}\n", json!({ "got": got, "at": when }));
    let mut lines = [
        at(
            1_000,
            json!({ "id": 1, "result": { "protocolVersion": 1 } }),
        ),
        at(1_500, started("theirs", "a", "Research")),
        at(1_600, started("theirs", "b", "Write")),
        at(
            9_000,
            stands("b", json!({ "state": "idle", "stopReason": "cancelled" })),
        ),
        at(
            125_500,
            stands("a", json!({ "state": "idle", "stopReason": "end_turn" })),
        ),
    ]
    .concat();
    std::fs::write(&path, &lines).expect("written");
    let times = |reading: &Reading| -> Vec<(Option<u64>, Option<u64>)> {
        reading
            .agents()
            .iter()
            .map(|sub| (sub.began, sub.ended))
            .collect()
    };
    assert_eq!(
        times(&reading(&folder)),
        [(Some(1_500), Some(125_500)), (Some(1_600), Some(9_000))]
    );
    // Told to work again, it begins again, and has not ended since; how it stands again says
    // nothing new of when.
    lines.push_str(&at(200_000, stands("b", json!({ "state": "running" }))));
    lines.push_str(&at(201_000, stands("b", json!({ "state": "running" }))));
    std::fs::write(&path, &lines).expect("written");
    assert_eq!(times(&reading(&folder))[1], (Some(200_000), None));
    // A log kept before lines said when says nothing of it.
    let (old, _log) = kept();
    std::fs::write(
        log::file(old.path(), ID),
        format!("{}\n", json!({ "got": started("theirs", "a", "Research") })),
    )
    .expect("written");
    assert_eq!(times(&reading(&old)), [(None, None)]);
}

#[test]
fn what_an_agent_started_asks_is_its_own_and_outlasts_the_turn() {
    use super::super::SubState::NeedsYou;
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "codex-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Fan out" }])));
    log.got(&started("theirs", "a", "Clean up"));
    log.got(&stands("a", json!({ "state": "requires_action" })));
    log.got(
        &json!({ "id": 9, "method": "session/request_permission", "params": {
        "sessionId": "a", "toolCall": { "toolCallId": "c1", "title": "rm -rf build" },
        "options": [{ "optionId": "once", "name": "Allow", "kind": "allow_once" }] } }),
    );
    // The turn ends with the agent waiting: what it asks waits too.
    log.got(&json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
    let reading = reading(&folder);
    let [asked] = reading.live().asks.as_slice() else {
        panic!("{:?}", reading.live().asks);
    };
    assert_eq!(asked.by, Some(("a".to_owned(), "Clean up".to_owned())));
    // What it asks leave for is a step it takes, which its row says, and none of the
    // conversation's own.
    assert_eq!(asked.step, None);
    assert_eq!(
        rows(&reading.parts()[1]),
        [(
            "Clean up".to_owned(),
            NeedsYou,
            1,
            "rm -rf build".to_owned()
        )]
    );
    assert_eq!(reading.parts().len(), 2);
    // Started by Codex, it was told by Codex.
    assert_eq!(reading.agent(), "Codex");
}

#[test]
fn how_an_agent_ends_is_its_row_and_one_its_bridge_took_with_it_is_stopped() {
    use super::super::SubState::{Failed, Stopped, Working};
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    for child in ["a", "b", "c"] {
        log.got(&started("theirs", child, child));
    }
    log.got(&stands(
        "a",
        json!({ "state": "idle", "stopReason": "cancelled" }),
    ));
    log.got(&stands(
        "b",
        json!({ "state": "idle", "stopReason": "error" }),
    ));
    let states = |reading: &Reading| {
        rows(&reading.parts()[1])
            .into_iter()
            .map(|row| row.1)
            .collect::<Vec<_>>()
    };
    assert_eq!(states(&reading(&folder)), [Stopped, Failed, Working]);
    // The bridge ended: the one at work went with it.
    log.note(&json!({ "ended": 0 }));
    assert_eq!(states(&reading(&folder)), [Stopped, Failed, Stopped]);
}

#[test]
fn an_agent_told_more_later_and_one_started_by_another_are_in_the_conversation() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    log.got(&started("theirs", "a", "Research"));
    log.got(&message("theirs", "t1", ("theirs", "a"), "Look at banks."));
    // One the agent started starts its own: its row is in the conversation, where it was
    // started, beside the one that started it while nothing was said since.
    log.got(&started("a", "a1", "Banks in Texas"));
    log.got(&message("a", "t2", ("a", "a1"), "Only Texas."));
    log.got(&chunk("Meanwhile, here is what I know."));
    // Told more later, the conversation says its agent wrote to it, once though both
    // transcripts tell it; what one agent tells another again is theirs.
    for session in ["theirs", "a"] {
        log.got(&message(
            session,
            "t3",
            ("theirs", "a"),
            "Credit unions too.",
        ));
    }
    log.got(&message("a", "t4", ("a", "a1"), "And Dallas."));
    let reading = reading(&folder);
    let parts = reading.parts();
    let titles: Vec<String> = rows(&parts[1]).into_iter().map(|row| row.0).collect();
    assert_eq!(titles, ["Research", "Banks in Texas"]);
    assert_eq!(
        parts[2..],
        [
            Part::Said {
                text: "Meanwhile, here is what I know.".to_owned()
            },
            did(&["Wrote to Research"])
        ]
    );
    assert_eq!(busy(&reading), ["a", "a1"]);
}

#[test]
fn words_of_another_message_are_a_part_of_their_own() {
    let (folder, mut log) = kept();
    log.sent(&prompt(3, json!([{ "type": "text", "text": "Go" }])));
    let said = |text: &str, message: &str| {
        update(
            json!({ "sessionUpdate": "agent_message_chunk", "messageId": message,
            "content": { "type": "text", "text": text } }),
        )
    };
    // An agent that works on after its agents report says each thing as a message of its own.
    log.got(&said("Both are running.", "m1"));
    log.got(&said(" I'll wait.", "m1"));
    log.got(&said("One has finished.", "m2"));
    let reading = reading(&folder);
    let text = |text: &str| Part::Said {
        text: text.to_owned(),
    };
    assert_eq!(
        reading.parts(),
        [
            you("Go"),
            text("Both are running. I'll wait."),
            text("One has finished.")
        ]
    );
}

#[test]
fn an_option_s_role_is_what_the_protocol_s_category_says_it_chooses() {
    let (folder, mut log) = kept();
    let values = json!([{ "value": "a" }, { "value": "b" }]);
    let option = |id: &str, category: Value| json!({ "id": id, "category": category, "type": "select", "options": values });
    let options = json!([
        option("model", json!("model")),
        option("reasoning_effort", json!("thought_level")),
        option("mode", json!("mode")),
        option("collaboration_mode", json!("collaboration_mode")),
        option("agent", Value::Null),
    ]);
    log.got(&json!({ "id": 2, "result": { "configOptions": options } }));
    let read = reading(&folder);
    let roles: Vec<Role> = read.live().settings.iter().map(|set| set.role).collect();
    assert_eq!(
        roles,
        [
            Role::Model,
            Role::Effort,
            Role::Mode,
            Role::Other,
            Role::Other
        ]
    );
    // An agent with modes alone has them as its mode.
    let (folder, mut log) = kept();
    log.got(
        &json!({ "id": 2, "result": { "modes": { "currentModeId": "plan",
        "availableModes": [{ "id": "plan" }, { "id": "build" }] } } }),
    );
    assert_eq!(reading(&folder).live().settings[0].role, Role::Mode);
}

#[test]
fn the_limits_of_the_plan_are_as_the_agent_last_said_they_stand() {
    let (folder, mut log) = kept();
    let limits = |params: Value| json!({ "method": "quota/status_update", "params": params });
    // As Claude's adapter sent them, 2026-12-20: two meters and a pool's meter of the same
    // name, one meter that says nothing of how much is used, and a pool with none.
    log.got(&limits(json!({ "pools": [
        { "label": "Plan usage", "poolId": "plan", "state": "available", "meters": [
            { "label": "Weekly limit", "meterId": "seven_day", "window": "P7D",
              "resetsAt": "2026-12-22T22:00:00.000Z", "status": "warning", "usedPercent": 80.9 },
            { "label": "Weekly limit (overage included)", "status": "ok", "usedPercent": 38 },
        ] },
        { "label": "Fable weekly", "meters": [
            { "label": "Weekly limit", "resetsAt": "2026-12-22T22:00:00.000Z" },
        ] },
        { "label": "Extra usage", "meters": [], "state": "unavailable" },
    ] })));
    let read = reading(&folder);
    let limit = |name: &str, used_percent: Option<u8>, resets: &str, stands: Stands| Limit {
        name: name.to_owned(),
        used_percent,
        resets: resets.to_owned(),
        stands,
    };
    let week = "2026-12-22T22:00:00.000Z";
    assert_eq!(
        read.live().limits,
        [
            limit("Weekly limit", Some(80), week, Stands::Near),
            limit(
                "Weekly limit (overage included)",
                Some(38),
                "",
                Stands::Free
            ),
            limit("Fable weekly", None, week, Stands::Free),
        ]
    );
    let told = read.live().revision;

    // The next notice takes their place: used up by what the agent says or by its number,
    // near by its number alone, and never a hundred until it is.
    log.got(&limits(json!({ "pools": [{ "label": "Usage", "meters": [
        { "label": "5-hour limit", "status": "exceeded", "usedPercent": 100 },
        { "label": "Weekly limit", "usedPercent": 99.6 },
        { "label": "Monthly limit", "usedPercent": 100.0 },
        { "label": "  ", "usedPercent": 100 },
    ] }] })));
    let read = reading(&folder);
    let stands: Vec<(&str, Option<u8>, Stands)> = read
        .live()
        .limits
        .iter()
        .map(|limit| (limit.name.as_str(), limit.used_percent, limit.stands))
        .collect();
    assert_eq!(
        stands,
        [
            ("5-hour limit", Some(100), Stands::Reached),
            ("Weekly limit", Some(99), Stands::Near),
            ("Monthly limit", Some(100), Stands::Reached),
            // A meter called nothing is called what its pool is.
            ("Usage", Some(100), Stands::Reached),
        ]
    );
    assert!(read.live().revision > told);
    // Said again as it stands, nothing has changed.
    let told = read.live().revision;
    log.got(&limits(json!({ "pools": [{ "label": "Usage", "meters": [
        { "label": "5-hour limit", "status": "exceeded", "usedPercent": 100 },
        { "label": "Weekly limit", "usedPercent": 99.6 },
        { "label": "Monthly limit", "usedPercent": 100.0 },
        { "label": "  ", "usedPercent": 100 },
    ] }] })));
    assert_eq!(reading(&folder).live().revision, told);
}

#[test]
fn what_says_where_to_sign_in_shows_as_it_was_said_with_its_address_a_link() {
    let (folder, mut log) = kept();
    let far = format!("https://a.example/o/auth?of={}", "x".repeat(100));
    log.note(&json!({ "signing-in": "Claude" }));
    // Claude's own program says the first two in one go, and Grok's the last two.
    log.note(&json!({ "says": [
        format!("If the browser didn't open, visit: {far}"),
        "Paste code here if prompted >",
    ] }));
    log.note(
        &json!({ "says": ["# To *sign* in, open (https://b.example/a_b?c=AB-12).", "AB-12"] }),
    );
    log.note(&json!({ "says": [] }));
    let said = |text: String| Part::Said { text };
    let read = reading(&folder);
    let first = format!(
        "If the browser didn't open, visit: [https://a.example/o/auth?…]({far})\n\n\
         Paste code here if prompted >"
    );
    let second = "\\# To \\*sign\\* in, open \
                  ([https://b.example/a\\_b?c=AB-12](https://b.example/a_b?c=AB-12)).\n\nAB-12";
    assert_eq!(
        read.parts(),
        [
            did(&["Signing in with Claude…"]),
            said(first),
            said(second.to_owned())
        ]
    );
    // It is what leads anywhere as it is drawn, and nothing else in it is.
    let drawn = crate::page::inline::parse(second.split_once('\n').expect("two").0);
    let text: String = drawn.iter().map(|part| part.text.as_str()).collect();
    assert_eq!(
        text,
        "# To *sign* in, open (https://b.example/a_b?c=AB-12)."
    );
    let links = drawn.iter().filter_map(|part| part.link.as_ref());
    let mut links: Vec<&str> = links.map(|link| link.href.as_str()).collect();
    links.dedup();
    assert_eq!(links, ["https://b.example/a_b?c=AB-12"]);

    // Nothing said where, so it is said that a browser may have opened, and on which computer.
    log.note(&json!({ "signing-in-there": true }));
    let read = reading(&folder);
    let last = did(&[
        "If a browser opened, finish signing in there. It is on the computer this session runs on.",
    ]);
    assert_eq!(read.parts().last(), Some(&last));
}

#[test]
fn the_ways_of_signing_in_the_bridge_lists_are_asked_of_the_person_until_one_is_picked() {
    let (folder, mut log) = kept();
    let listed = json!({ "sign-in": { "ways": [
        { "id": "chat-gpt", "name": "ChatGPT", "about": "Use ChatGPT to authenticate" },
        { "id": "by-code", "name": "Code", "about": "" },
        { "name": "No id" },
    ] } });
    log.note(&listed);
    let read = reading(&folder);
    let [ask] = read.live().asks.as_slice() else {
        panic!("{:?}", read.live().asks);
    };
    let way = |id: &str, name: &str, about: &str| Way {
        id: id.to_owned(),
        name: name.to_owned(),
        about: about.to_owned(),
    };
    assert_eq!(ask.title, "Sign in");
    assert_eq!(
        ask.wants,
        Wants::SignIn(vec![
            way("chat-gpt", "ChatGPT", "Use ChatGPT to authenticate"),
            way("by-code", "Code", ""),
        ])
    );
    // Asked by the bridge, it is no request of the agent's: no answer to one settles it.
    assert!(ask.request.is_object());
    assert_eq!(ask.allowing_once(), None);
    let asked = read.live().revision;

    // Picked, the agent signs the person in, and they are asked no longer.
    log.note(&json!({ "signing-in": "API Key" }));
    let read = reading(&folder);
    assert!(read.live().asks.is_empty());
    assert!(read.live().revision > asked);
    assert_eq!(read.parts(), [did(&["Signing in with API Key…"])]);

    // Refused, the ways are listed again, once however often.
    log.note(&json!({ "error": { "text": "Sign-in did not complete", "code": -32000 } }));
    log.note(&listed);
    log.note(&listed);
    let read = reading(&folder);
    assert_eq!(read.live().asks.len(), 1);
    // A bridge that begins again asks anew or not at all.
    log.note(&json!({ "opened": { "agent": "codex-acp", "folder": "/work" } }));
    assert!(reading(&folder).live().asks.is_empty());
}

#[test]
fn the_account_is_the_one_the_agent_tells_of_until_the_person_is_signed_out() {
    let (folder, mut log) = kept();
    let told = |params: Value| json!({ "method": "auth/status_update", "params": params });
    log.sent(&json!({ "id": 1, "method": "initialize", "params": {} }));
    log.got(&json!({ "id": 1, "result": { "protocolVersion": 1,
        "agentCapabilities": { "auth": { "logout": {}, "status": {} } } } }));
    // As Claude's adapter sent it, 2026-12-20, with a second account that is not in use.
    log.got(&told(json!({ "state": "authenticated", "accounts": [
        { "active": false, "email": "old@example.com", "label": "Claude Pro" },
        { "active": true, "email": "someone@example.com", "label": "Claude Max",
          "organization": "Someone's Organization" },
    ] })));
    let read = reading(&folder);
    let account = Account {
        label: "Claude Max".to_owned(),
        email: "someone@example.com".to_owned(),
    };
    assert_eq!(read.live().account, Some(account));
    assert!(read.live().signs_out);
    let told_at = read.live().revision;

    // Signed out by the bridge, there is none, and the conversation says so.
    log.note(&json!({ "signed-out": true }));
    let read = reading(&folder);
    assert_eq!(read.live().account, None);
    assert!(read.live().revision > told_at);
    assert_eq!(read.parts(), [did(&["Signed out."])]);

    // An agent that says the person is not signed in names no account, whatever it lists;
    // and one that says nothing of signing out does not.
    let (folder, mut log) = kept();
    log.got(&json!({ "id": 1, "result": { "protocolVersion": 1, "agentCapabilities": {} } }));
    log.got(&told(json!({ "state": "unauthenticated",
        "accounts": [{ "active": true, "label": "Not logged in" }] })));
    let read = reading(&folder);
    assert_eq!(read.live().account, None);
    assert!(!read.live().signs_out);
}

/// The agent names the place `place`, which it can go back to when `goes_back`.
fn place(place: &str, goes_back: bool) -> Value {
    let can = if goes_back {
        json!({ "fork": {}, "rewind": {} })
    } else {
        Value::Null
    };
    update(json!({ "sessionUpdate": "cursor_update", "cursorId": place, "capabilities": can }))
}

fn said_text(id: u64, text: &str) -> Value {
    prompt(id, json!([{ "type": "text", "text": text }]))
}

/// A log of three things said and answered, with a place noted before the second and the
/// third.
fn said_thrice() -> (tempfile::TempDir, Log) {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    for (id, text) in [(3, "First"), (4, "Second"), (5, "Third")] {
        log.sent(&said_text(id, text));
        if id > 3 {
            let to = format!("before:m{id}");
            log.got(&place(&to, true));
            log.note(&json!({ "back": { "to": to, "said": id } }));
        }
        log.got(&step(&format!("t{id}"), &format!("Read {text}.md")));
        log.got(&chunk(&format!("{text} done.")));
        log.got(&json!({ "id": id, "result": { "stopReason": "end_turn" } }));
    }
    (folder, log)
}

#[test]
fn the_agent_can_go_back_to_before_what_the_bridge_notes_a_place_for() {
    let (folder, mut log) = said_thrice();
    let read = reading(&folder);
    // Each thing said is followed by a step and an answer: the second is part 3.
    assert_eq!(read.parts()[3], you("Second"));
    let places: Vec<Option<&str>> = (0..9).map(|part| read.log().back_to(part)).collect();
    let mut wanted = vec![None; 9];
    (wanted[3], wanted[6]) = (Some("before:m4"), Some("before:m5"));
    assert_eq!(places, wanted);
    // One the agent says it goes back to no longer is one no more.
    log.got(&place("before:m5", false));
    let read = reading(&folder);
    assert_eq!(read.log().back_to(6), None);
    assert_eq!(read.log().back_to(3), Some("before:m4"));
    // Nor is any once it compacted its context: it holds what was said only as a summary.
    log.got(&update(json!({ "sessionUpdate": "compaction_update",
        "compactionId": "c1", "status": "in_progress" })));
    assert_eq!(reading(&folder).log().back_to(3), Some("before:m4"));
    log.got(&update(json!({ "sessionUpdate": "compaction_update",
        "compactionId": "c1", "status": "completed" })));
    assert_eq!(reading(&folder).log().back_to(3), None);
}

#[test]
fn once_the_agent_went_back_what_was_said_from_there_on_is_read_no_longer() {
    let (folder, mut log) = said_thrice();
    log.sent(&json!({ "id": 6, "method": "session/rewind",
        "params": { "sessionId": "theirs", "cursorId": "before:m4" } }));
    // Said while the agent goes back, it is said from there.
    log.sent(&said_text(7, "Second, another way"));
    let asked = reading(&folder);
    assert_eq!(asked.parts().len(), 10);
    assert_eq!(asked.replaced(), 0);

    log.got(&update(
        json!({ "sessionUpdate": "session_rewound", "cursorId": "before:m4" }),
    ));
    log.got(&json!({ "id": 6, "result": {} }));
    let went = reading(&folder);
    assert_eq!(
        went.parts(),
        [
            you("First"),
            did(&["Read First.md"]),
            Part::Said {
                text: "First done.".to_owned()
            },
            did(&["Went back to here. Changes to files were kept."]),
            you("Second, another way"),
        ]
    );
    // Who shows the parts begins again, and the places that went with them are none.
    assert_eq!(went.replaced(), 1);
    assert_eq!((0..9).find_map(|part| went.log().back_to(part)), None);

    // The turn that follows is read as any, with its place before what was said in it.
    log.got(&place("before:m7", true));
    log.note(&json!({ "back": { "to": "before:m7", "said": 7 } }));
    log.got(&step("t7", "Read Second.md"));
    log.got(&chunk("Done another way."));
    log.got(&json!({ "id": 7, "result": { "stopReason": "end_turn" } }));
    let read = reading(&folder);
    assert_eq!(read.log().back_to(4), Some("before:m7"));
    assert_eq!(
        read.parts()[5..],
        [
            did(&["Read Second.md"]),
            Part::Said {
                text: "Done another way.".to_owned()
            },
        ]
    );
}

#[test]
fn an_agent_that_does_not_go_back_leaves_the_conversation_as_it_was() {
    let (folder, mut log) = said_thrice();
    log.sent(&json!({ "id": 6, "method": "session/rewind",
        "params": { "sessionId": "theirs", "cursorId": "before:m4" } }));
    log.got(&json!({ "id": 6, "error": { "code": -32603, "message": "Not rewound." } }));
    log.note(&json!({ "error": { "text": "Not rewound.", "code": -32603 } }));
    let read = reading(&folder);
    assert_eq!(read.parts().len(), 10);
    assert_eq!(read.parts()[9], did(&["Not rewound."]));
    assert_eq!(read.replaced(), 0);
    assert_eq!(read.log().back_to(3), Some("before:m4"));
    // A later answer with the same number, another bridge's, goes back nowhere.
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.got(&json!({ "id": 6, "result": {} }));
    assert_eq!(reading(&folder).parts().len(), 10);
}

#[test]
fn an_earlier_conversation_said_again_has_the_places_its_agent_names() {
    let (folder, mut log) = kept();
    log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
    log.note(&json!({ "earlier": { "session": "theirs" } }));
    log.sent(&json!({ "id": 5, "method": "session/load",
        "params": { "sessionId": "theirs", "cwd": "/work", "mcpServers": [] } }));
    let said = |text: &str| {
        update(json!({ "sessionUpdate": "user_message_chunk",
            "content": { "type": "text", "text": text } }))
    };
    log.got(&said("First"));
    log.got(&chunk("First done."));
    log.got(&said("Second"));
    // Each place follows the words it is before.
    log.got(&place("before:m2", true));
    log.got(&chunk("Second done."));
    log.got(&place("after:m2", false));
    log.got(&json!({ "id": 5, "result": {} }));
    let read = reading(&folder);
    assert_eq!(read.parts()[3], you("Second"));
    let places: Vec<Option<&str>> = (0..5).map(|part| read.log().back_to(part)).collect();
    assert_eq!(places, [None, None, None, Some("before:m2"), None]);
    // Begun anew, the agent's conversation is another: its places went with the one before.
    log.note(&json!({ "anew": true }));
    assert_eq!(reading(&folder).log().back_to(3), None);
}
