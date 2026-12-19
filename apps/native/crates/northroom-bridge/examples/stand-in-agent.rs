//! A stand-in agent: a program that speaks the Agent Client Protocol as an agent does, with
//! nothing behind it, for checking the bridge and the app without a real agent. It answers
//! each thing said with `You said: …`; something said with `ask` in it has it ask for leave
//! first, with `question` in it has it ask two questions, and with `slow` in it has it wait
//! until it is stopped. `todo` has it keep a list of what it does, `think` has it think
//! first, `full` has it say its context is nearly full, `title` has it name the
//! conversation, and `code` has it say first an answer longer than a window, with a code
//! block a step. `render` has it first read a long log, a step that holds hundreds of lines,
//! and say a table whose cells hold Markdown and a diagram drawn in text wider than a
//! window's column. `agents` has it start ten agents of its own (the protocol's subagents)
//! and end its turn while the first works on, which a stop ends, and the second asks for
//! leave; the other eight take a step a second, each saying what the step is for as Claude
//! does, the third for two seconds and the tenth for nine, and then send back what they found.
//! `receipt` has it first say what a finished change came to, with a picture from before the
//! change beside one from after it: `before.png` and `after.png` in the system's temporary
//! folder's `nr-receipt`, which the check puts there.
//! Started with `STAND_IN_SIGNS_IN` set, it opens no conversation until it is signed in to, the
//! one way it has.

use serde_json::{json, Value};
use std::io::{BufRead, Write};

/// What the stand-in is in the middle of.
#[derive(Default)]
struct Agent {
    model: String,
    effort: String,
    /// The prompt it waits to end: its id, and what it waits for.
    waits: Option<(Value, Waits)>,
    /// It opens no conversation: the person is to sign in first.
    signed_out: bool,
    /// How many conversations it has opened anew: each is named by its number.
    opened: u64,
}

/// The variable that has the stand-in want a sign-in first.
const SIGNS_IN: &str = "STAND_IN_SIGNS_IN";
/// The most letters of what was said that are said back.
const SAID_BACK_MOST: usize = 200;

/// What ends the prompt the stand-in waits on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waits {
    /// Being stopped.
    Stop,
    /// The answer to its request for leave.
    Leave,
    /// The answers to its questions.
    Answers,
}

fn main() {
    let mut agent = Agent {
        model: "smart".to_owned(),
        effort: "medium".to_owned(),
        waits: None,
        signed_out: std::env::var_os(SIGNS_IN).is_some(),
        opened: 0,
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        agent.hear(&message);
    }
}

fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

fn answer(id: &Value, result: Value) {
    say(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
}

fn update(update: Value) {
    update_in("stand-in-1", update);
}

/// Tells of `update` in the session `session`: the conversation's, or an agent's it started.
fn update_in(session: &str, update: Value) {
    say(&json!({ "jsonrpc": "2.0", "method": "session/update",
        "params": { "sessionId": session, "update": update } }));
}

/// How many agents `agents` starts.
const AGENTS: usize = 10;
/// The request for leave the second of them makes.
const AGENT_ASKS: u64 = 902;

/// The session of the agent numbered `n` that `agents` starts.
fn agent(n: usize) -> String {
    format!("stand-in-agent-{n}")
}

/// The agent numbered `n` stands as `state`, which `reason` ended when it is `idle`.
fn agent_stands(n: usize, state: &str, reason: Option<&str>) {
    let mut stands = json!({ "state": state });
    if let Some(reason) = reason {
        stands["stopReason"] = json!(reason);
    }
    update(
        json!({ "sessionUpdate": "subagent_update", "sessionId": agent(n),
        "state": stands }),
    );
}

/// A message between the conversation's session and the agent numbered `n`'s, `to_agent` or
/// back, as both transcripts tell it.
fn agent_message(n: usize, to_agent: bool, text: &str) {
    let (from, to) = match to_agent {
        true => ("stand-in-1".to_owned(), agent(n)),
        false => (agent(n), "stand-in-1".to_owned()),
    };
    let message = json!({ "sessionUpdate": "session_message",
        "messageId": format!("m{n}-{to_agent}"), "senderSessionId": from,
        "recipientSessionId": to, "content": [{ "type": "text", "text": text }] });
    update_in(&from, message.clone());
    update_in(&to, message);
}

/// Starts `AGENTS` agents: the first works on until it is stopped, the second asks for leave,
/// and the rest each read a part, a step a second, and send back what they found.
fn start_agents() {
    for n in 1..=AGENTS {
        update(
            json!({ "sessionUpdate": "subagent_update", "sessionId": agent(n),
            "title": format!("Read part {n}"), "description": "general-purpose",
            "state": { "state": "running" }, "capabilities": { "cancel": {} } }),
        );
        agent_message(
            n,
            true,
            &format!("Read part {n} of the notes and say what it holds."),
        );
    }
    update_in(
        &agent(1),
        json!({ "sessionUpdate": "tool_call", "toolCallId": "a1",
        "title": "Fetch example.com", "kind": "fetch", "status": "in_progress",
        "rawInput": { "url": "https://example.com", "description": "Fetch the page the notes cite" } }),
    );
    update_in(
        &agent(2),
        json!({ "sessionUpdate": "tool_call", "toolCallId": "a2",
        "title": "Delete part-2.md", "kind": "delete", "status": "pending" }),
    );
    say(
        &json!({ "jsonrpc": "2.0", "id": AGENT_ASKS, "method": "session/request_permission",
        "params": { "sessionId": agent(2),
            "toolCall": { "toolCallId": "a2", "title": "Delete part-2.md" },
            "options": [
                { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                { "optionId": "no", "name": "Deny", "kind": "reject_once" },
            ] } }),
    );
    agent_stands(2, "requires_action", None);
    std::thread::spawn(|| {
        for second in 1..AGENTS {
            for n in 3..=AGENTS {
                read_on(n, second);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
    words("Started ten agents. The first is still at work.");
}

/// The agent numbered `n` at second `second` of its work: a step, as Claude takes one, with a
/// command and what it is for; or, at second `n - 1`, what it found sent back, and its end.
fn read_on(n: usize, second: usize) {
    let command = format!("cd /work && grep -n 'part {n}' notes/part-{n}.md | head -{second}0");
    if second + 1 < n {
        update_in(
            &agent(n),
            json!({ "sessionUpdate": "tool_call",
            "toolCallId": format!("a{n}-{second}"), "title": command,
            "kind": "execute", "status": "completed",
            "rawInput": { "command": command,
                "description": format!("Read lines {}–{} of part {n}", second * 10 - 9, second * 10) } }),
        );
    } else if second + 1 == n {
        let found = format!("Part {n} holds {} lines, none of them wrong.", n * 12);
        update_in(
            &agent(n),
            json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": found } }),
        );
        agent_message(n, false, &found);
        agent_stands(n, "idle", Some("end_turn"));
    }
}

/// The person answered the second agent's request for leave: it does as told and sends back
/// what it did.
fn agent_answered(message: &Value) {
    let picked = message
        .pointer("/result/outcome/optionId")
        .and_then(Value::as_str);
    let (status, said) = match picked {
        Some("yes") => ("completed", "Deleted part-2.md."),
        _ => ("failed", "Left part-2.md alone."),
    };
    update_in(
        &agent(2),
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a2",
        "status": status }),
    );
    update_in(
        &agent(2),
        json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": said } }),
    );
    agent_message(2, false, said);
    agent_stands(2, "idle", Some("end_turn"));
}

fn words(text: &str) {
    update(json!({ "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": text } }));
}

impl Agent {
    fn hear(&mut self, message: &Value) {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let params = &message["params"];
        match message.get("method").and_then(Value::as_str) {
            Some("initialize") => answer(&id, hello(self.signed_out)),
            Some("authenticate") => {
                self.signed_out = params["methodId"] != "stand-in.example";
                answer(&id, json!({}));
            }
            Some("session/new") if self.signed_out => say(&json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32000, "message": "Authentication required" } })),
            Some("session/new") => {
                self.opened += 1;
                let session = format!("stand-in-{}", self.opened);
                answer(
                    &id,
                    json!({ "sessionId": session, "configOptions": self.options() }),
                );
                update(commands());
            }
            Some("session/list") => answer(&id, earlier()),
            Some("session/close") => answer(&id, json!({})),
            Some("session/load") => {
                update(json!({ "sessionUpdate": "user_message_chunk",
                    "content": { "type": "text", "text": "What was said before?" } }));
                words("Said before.");
                answer(&id, json!({ "configOptions": self.options() }));
                update(commands());
            }
            Some("session/prompt") => self.prompted(id, params),
            Some("session/set_config_option") => self.set(&id, params),
            // An agent it started is stopped on its own; the conversation's stop ends its turn.
            Some("session/cancel") => match params["sessionId"].as_str() {
                Some(session) if session.starts_with("stand-in-agent-") => {
                    let n = session.trim_start_matches("stand-in-agent-");
                    agent_stands(n.parse().unwrap_or(0), "idle", Some("cancelled"));
                }
                _ => self.end("cancelled"),
            },
            None => self.answered(message),
            Some(_) => say(&json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": "Method not found" } })),
        }
    }

    fn options(&self) -> Value {
        json!([
            { "id": "model", "name": "Model", "category": "model", "type": "select",
              "currentValue": self.model, "options": [
                { "value": "fast", "name": "Fast", "description": "Quick answers" },
                { "value": "smart", "name": "Smart", "description": "Careful answers" },
              ] },
            { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
              "currentValue": self.effort, "options": [
                { "value": "low", "name": "Low" },
                { "value": "medium", "name": "Medium" },
                { "value": "high", "name": "High" },
              ] },
        ])
    }

    fn set(&mut self, id: &Value, params: &Value) {
        let value = params["value"].as_str().unwrap_or("").to_owned();
        match params["configId"].as_str() {
            Some("model") => self.model = value,
            Some("effort") => self.effort = value,
            _ => {}
        }
        answer(id, json!({ "configOptions": self.options() }));
    }

    fn prompted(&mut self, id: Value, params: &Value) {
        let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
        let kind = |block: &&Value| block["type"].as_str().map(str::to_owned);
        let text: String = blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect();
        let pictures = blocks
            .iter()
            .filter(|block| kind(block).as_deref() == Some("image"))
            .count();
        let links = blocks
            .iter()
            .filter(|block| kind(block).as_deref() == Some("resource_link"))
            .count();
        said_first(&text);
        if text.contains("question") {
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t2",
                "title": "Ask about the wall", "kind": "other", "status": "pending" }));
            say(&questions());
            self.waits = Some((id, Waits::Answers));
        } else if text.contains("ask") {
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t1",
                "title": "Delete old receipts", "kind": "delete", "status": "pending" }));
            say(
                &json!({ "jsonrpc": "2.0", "id": 900, "method": "session/request_permission",
                "params": { "sessionId": "stand-in-1",
                    "toolCall": { "toolCallId": "t1", "title": "Delete old receipts",
                        "rawInput": { "command": "rm receipts/2019/*.pdf" },
                        "content": [{ "type": "diff", "path": "receipts/index.md",
                            "oldText": "# Receipts\n- 2019\n- 2020\n",
                            "newText": "# Receipts\n- 2020\n- 2021\n" }] },
                    "options": [
                        { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                        { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
                        { "optionId": "no", "name": "Deny", "kind": "reject_once" },
                    ] } }),
            );
            self.waits = Some((id, Waits::Leave));
        } else if text.contains("agents") {
            start_agents();
            answer(&id, json!({ "stopReason": "end_turn" }));
        } else if text.contains("slow") {
            words("Thinking it over");
            self.waits = Some((id, Waits::Stop));
        } else {
            update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t0",
                "title": "Read notes.md", "kind": "read", "status": "completed",
                "rawInput": { "file_path": "/work/notes.md" },
                "content": [{ "type": "content", "content": { "type": "text",
                    "text": "```\n1\t# Notes\n2\tBuy paint.\n```" } }] }));
            // Something said at length is not said back whole.
            let said: String = text.chars().take(SAID_BACK_MOST).collect();
            words(&format!("You said: {said}"));
            words(&format!(
                " ({pictures} pictures, {links} links, {} model, {} effort)",
                self.model, self.effort
            ));
            answer(&id, json!({ "stopReason": "end_turn" }));
        }
    }

    /// The bridge answered the request for leave, or the questions.
    fn answered(&mut self, message: &Value) {
        if message["id"] == AGENT_ASKS {
            return agent_answered(message);
        }
        match self.waits {
            Some((_, Waits::Leave)) => {}
            Some((_, Waits::Answers)) => {
                update(
                    json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t2",
                    "status": "completed" }),
                );
                words(&format!("You answered: {}", message["result"]));
                return self.end("end_turn");
            }
            _ => return,
        }
        let picked = message
            .pointer("/result/outcome/optionId")
            .and_then(Value::as_str);
        let allowed = matches!(picked, Some("yes" | "always"));
        let status = if allowed { "completed" } else { "failed" };
        update(
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": status }),
        );
        words(if allowed { "Deleted." } else { "Left alone." });
        self.end("end_turn");
    }

    fn end(&mut self, reason: &str) {
        if let Some((id, _)) = self.waits.take() {
            answer(&id, json!({ "stopReason": reason }));
        }
    }
}

/// What some words in what was `said` have the stand-in do before it answers.
fn said_first(said: &str) {
    if said.contains("title") {
        update(
            json!({ "sessionUpdate": "session_info_update", "title": "Painting the wall",
            "updatedAt": "2026-12-10T23:08:49.121Z" }),
        );
    }
    if said.contains("think") {
        for thought in ["The wall is north-facing. ", "A warm colour suits it."] {
            update(json!({ "sessionUpdate": "agent_thought_chunk",
                "content": { "type": "text", "text": thought } }));
        }
    }
    if said.contains("todo") {
        let list = |first: &str, second: &str| {
            json!({ "sessionUpdate": "plan", "entries": [
                { "content": "Pick the paint", "priority": "high", "status": first },
                { "content": "Paint the wall", "priority": "medium", "status": second },
            ] })
        };
        update(list("in_progress", "pending"));
        update(list("completed", "in_progress"));
    }
    if said.contains("full") {
        update(json!({ "sessionUpdate": "usage_update", "used": 850_000, "size": 1_000_000 }));
    }
    said_at_length_first(said);
}

/// What some words in what was `said` have the stand-in say at length before it answers: a
/// log read and a table (`render`), a finished change with its pictures (`receipt`), and an
/// answer longer than a window (`code`).
fn said_at_length_first(said: &str) {
    if said.contains("render") {
        let log: String = (1..=400)
            .map(|line| {
                format!(
                    "{line}\t12:{:02}:{:02} worker {line} took {} ms\n",
                    line / 60,
                    line % 60,
                    line * 7 % 900
                )
            })
            .collect();
        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t9",
            "title": "Read server.log", "kind": "read", "status": "completed",
            "rawInput": { "file_path": "/work/server.log" },
            "content": [{ "type": "content", "content": { "type": "text",
                "text": format!("```\n{log}```") } }] }));
        words(RENDERED);
    }
    if said.contains("receipt") {
        words(&receipt(&std::env::temp_dir().join("nr-receipt")));
    }
    if said.contains("code") {
        // An answer longer than a window, with a code block a step: one to select across while
        // it scrolls, and blocks to copy.
        for step in 1..=12 {
            words(&format!(
                "Step {step}: run the check for part {step}, then read what it says.\n\n\
                 ```sh\ncargo test --lib part_{step}\n```\n\n"
            ));
        }
    }
}

/// What `receipt` has the stand-in say: a change it finished, the pictures before and after
/// it in `folder`, what it checked, and what it did not.
fn receipt(folder: &std::path::Path) -> String {
    format!(
        "The tab row now fades at an end where tabs are hidden, instead of cutting a tab off.\n\n\
         ![Before](<{}>) ![After](<{}>)\n\n\
         **Checked:** it builds, 9 tests, and a test that failed before the change passes \
         after it.\n\n**Not checked:** 40 tabs at once, and Windows.\n\n",
        folder.join("before.png").display(),
        folder.join("after.png").display()
    )
}

/// What `render` has the stand-in say: Markdown marks inside a table's cells, and a diagram
/// in a code block whose lines are wider than a conversation's column.
const RENDERED: &str = "Here is how the request travels.

| Area | Rows | Status |
|---|---|---|
| **Total** | **1,585** | `done` |
| Devices | 236 | *checked* on [the web](https://example.com) |

```text
┌────────────┐     ┌────────────┐     ┌────────────┐     ┌────────────┐     ┌────────────┐
│  Browser   │ ──▶ │   Worker   │ ──▶ │  Database  │ ──▶ │   Queue    │ ──▶ │   Mailer   │
└────────────┘     └────────────┘     └────────────┘     └────────────┘     └────────────┘
```

";

/// Two questions as Claude's adapter asks them: one answered with one of its choices, one
/// with any of them, and beside each a field for the person's own words.
fn questions() -> Value {
    let own = |about: &str| json!({ "type": "string", "title": "Other", "description": about });
    json!({ "jsonrpc": "2.0", "id": 901, "method": "elicitation/create", "params": {
        "sessionId": "stand-in-1", "toolCallId": "t2", "mode": "form",
        "message": "Please answer the following questions.",
        "requestedSchema": { "type": "object", "properties": {
            "question_0": { "type": "string", "title": "Colour",
                "description": "Which colour for the wall in the hall, where the light \
                    comes from the north all day, the floor is dark oak, and the door to the \
                    kitchen stays the green it is now?", "oneOf": [
                    { "const": "Blue", "title": "Blue", "description": "Calm, and cold in winter" },
                    { "const": "Ochre", "title": "Ochre", "description": "Warm in any light" },
                ] },
            "question_0_custom": own("Type your own answer, or add a note (optional)."),
            "question_1": { "type": "array", "title": "Rooms",
                "description": "Which rooms get it?", "items": { "anyOf": [
                    { "const": "Hall", "title": "Hall" },
                    { "const": "Kitchen", "title": "Kitchen" },
                    { "const": "Study", "title": "Study" },
                ] } },
            "question_1_custom": own("Type your own answer to add to your selection."),
        } },
    } })
}

fn hello(signs_in: bool) -> Value {
    let ways = if signs_in {
        json!([{ "id": "stand-in.example", "name": "Stand-in",
            "description": "Sign in with Stand-in" }])
    } else {
        json!([])
    };
    json!({
        "protocolVersion": 1,
        "agentCapabilities": { "loadSession": true, "promptCapabilities": { "image": true },
            "sessionCapabilities": { "list": {}, "close": {} } },
        "agentInfo": { "name": "stand-in", "title": "Stand-in", "version": "1.0.0" },
        "authMethods": ways,
    })
}

/// The conversations had before, as an agent lists them: not in order, one with no title.
fn earlier() -> Value {
    json!({ "sessions": [
        { "sessionId": "stand-in-old", "cwd": "/work", "title": "Taxes for the year",
          "updatedAt": "2026-11-02T09:30:00Z" },
        { "sessionId": "stand-in-0", "cwd": "/work", "title": "Sorting the receipts",
          "updatedAt": "2026-12-09T15:00:00.000Z" },
        { "sessionId": "stand-in-untitled", "cwd": "/work" },
    ] })
}

fn commands() -> Value {
    json!({ "sessionUpdate": "available_commands_update", "availableCommands": [
        { "name": "review", "description": "Review the changes" },
        { "name": "plan", "description": "Plan the work", "input": { "hint": "what to plan" } },
    ] })
}
