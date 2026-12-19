//! The real bridge, started as a session starts it, with a stand-in agent in place of a real
//! one: the registry kept in its folder lists the stand-in as a package, and the runner on its
//! `PATH` is a script that starts the stand-in.
#![cfg(unix)]

use northroom_bridge::order::Order;
use northroom_bridge::{log, KEEPS_IN, RESUMES};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

const BRIDGE: &str = env!("CARGO_BIN_EXE_northroom-bridge");
const PATIENCE: Duration = Duration::from_secs(20);

/// The stand-in agent's program, built beside the bridge's as an example.
fn stand_in() -> PathBuf {
    let built = Path::new(BRIDGE).parent().expect("the build's folder");
    built.join("examples").join("stand-in-agent")
}

/// A folder the bridge keeps its files in, with a registry that lists the stand-in, and a
/// folder with the runner that starts it.
fn kept() -> tempfile::TempDir {
    kept_for("")
}

/// `kept`, with the stand-in started with `set` before its command: variables it goes by.
fn kept_for(set: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("folder");
    let registry = json!({ "agents": [{ "id": "stand-in", "name": "Stand-in", "version": "1.0.0",
        "distribution": { "npx": { "package": "stand-in@1.0.0" } } }] });
    fs::write(folder.path().join("registry.json"), registry.to_string()).expect("registry");
    let runners = folder.path().join("bin");
    fs::create_dir(&runners).expect("bin");
    let runner = runners.join("npx");
    let script = format!("#!/bin/sh\n{set} exec '{}'\n", stand_in().display());
    fs::write(&runner, script).expect("runner");
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o755)).expect("runnable");
    folder
}

/// A bridge running, what it is told written to it and what it reports read from it.
struct Running {
    child: Child,
    orders: ChildStdin,
    reports: Receiver<String>,
}

impl Running {
    fn start(kept: &Path, arguments: &[&str]) -> Self {
        let path = std::env::var("PATH").unwrap_or_default();
        let mut child = Command::new(BRIDGE)
            .args(arguments)
            .args([KEEPS_IN.as_ref(), kept.as_os_str()])
            .env("PATH", format!("{}:{path}", kept.join("bin").display()))
            .current_dir(kept)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the bridge starts");
        let orders = child.stdin.take().expect("its input");
        let said = child.stdout.take().expect("its output");
        let (reports, heard) = mpsc::channel();
        std::thread::spawn(move || {
            // Each report ends with a bell.
            for report in BufReader::new(said).split(7) {
                let report = String::from_utf8_lossy(&report.unwrap_or_default()).into_owned();
                let words = report.rsplit("northroom;").next().unwrap_or("").to_owned();
                if reports.send(words).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            orders,
            reports: heard,
        }
    }

    fn order(&mut self, order: &Order) {
        self.orders
            .write_all(order.line().as_bytes())
            .expect("ordered");
        self.orders.flush().expect("ordered");
    }

    fn say(&mut self, text: &str, files: &[&Path]) {
        let files = files
            .iter()
            .map(|file| file.to_string_lossy().into_owned())
            .collect();
        self.order(&Order::Say {
            text: text.to_owned(),
            files,
        });
    }

    /// The next report that begins with `wanted`, the words after it.
    fn reported(&self, wanted: &str) -> String {
        loop {
            let report = self.reports.recv_timeout(PATIENCE);
            let report = report.unwrap_or_else(|_| panic!("no report of {wanted}"));
            if let Some(rest) = report.strip_prefix(wanted) {
                return rest.to_owned();
            }
        }
    }

    /// Closes what the bridge is told through, as a session ending does, and waits for it.
    fn end(mut self) -> i32 {
        drop(self.orders);
        self.child.wait().expect("ended").code().unwrap_or(-1)
    }
}

/// The lines of the log of `conversation`.
fn logged(kept: &Path, conversation: &str) -> Vec<Value> {
    let mut text = String::new();
    fs::File::open(log::file(kept, conversation))
        .expect("the log")
        .read_to_string(&mut text)
        .expect("read");
    text.lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .collect()
}

/// What the agent said in `lines`, joined.
fn said(lines: &[Value]) -> String {
    lines
        .iter()
        .filter_map(|line| line.pointer("/got/params/update/content/text")?.as_str())
        .collect()
}

#[test]
fn an_agent_that_wants_a_sign_in_first_is_signed_in_to() {
    let kept = kept_for("STAND_IN_SIGNS_IN=1");
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.say("Hello", &[]);
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let at = |wanted: &dyn Fn(&Value) -> bool| lines.iter().position(wanted).expect("logged");
    let refused = at(&|line| line.pointer("/got/error/code") == Some(&json!(-32000)));
    let noted = at(&|line| line.pointer("/note/signing-in") == Some(&json!("Stand-in")));
    let signed_in =
        at(&|line| line.pointer("/sent/params/methodId") == Some(&json!("stand-in.example")));
    let opened = at(&|line| line.pointer("/got/result/sessionId").is_some());
    assert!(refused < noted && noted < signed_in && signed_in < opened);
    // Nothing failed for the person to read.
    assert!(lines
        .iter()
        .all(|line| line.pointer("/note/error").is_none()));
}

#[test]
fn questions_are_answered_through_the_bridge_and_the_session_is_named() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");

    bridge.say("a question, and a title for this", &[]);
    // What the agent calls the conversation is the terminal's title.
    assert_eq!(bridge.reported("\u{1b}]2;"), "Painting the wall");
    assert_eq!(
        bridge.reported("question="),
        "Please answer the following questions."
    );
    bridge.reported("activity=needs-you");
    bridge.order(&Order::Reply {
        request: json!(901),
        content: Some(json!({ "question_0": "Ochre", "question_1": ["Hall"] })),
    });
    bridge.reported("activity=working");
    assert!(bridge.reported("said=").contains("Ochre"));
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let asked = lines
        .iter()
        .find(|line| line.pointer("/got/method") == Some(&json!("elicitation/create")));
    assert!(asked.is_some(), "the questions are kept");
    let answered = lines.iter().find_map(|line| {
        line.pointer("/sent/result")
            .filter(|result| result.get("action").is_some())
    });
    assert_eq!(
        answered,
        Some(&json!({ "action": "accept",
            "content": { "question_0": "Ochre", "question_1": ["Hall"] } }))
    );
}

#[test]
fn a_conversation_goes_through_the_bridge_and_is_kept() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    assert_eq!(conversation.len(), 36);
    bridge.reported("activity=idle");

    // Something said, with a picture and another file.
    let picture = kept.path().join("shot.png");
    fs::write(&picture, b"foo").expect("picture");
    let notes = kept.path().join("notes.md");
    fs::write(&notes, b"hello").expect("notes");
    bridge.say("Sort the receipts", &[&picture, &notes]);
    bridge.reported("activity=working");
    let last = bridge.reported("said=");
    assert_eq!(
        last,
        "You said: Sort the receipts (1 pictures, 1 links, smart model, medium effort)"
    );
    bridge.reported("activity=finished");

    // An option changed, then leave asked for and given.
    bridge.order(&Order::Set {
        option: "model".to_owned(),
        value: json!("fast"),
    });
    bridge.say("ask before you delete", &[]);
    assert_eq!(bridge.reported("allow="), "Delete old receipts;");
    bridge.reported("activity=needs-you");
    bridge.order(&Order::Answer {
        request: json!(900),
        option: Some("yes".to_owned()),
    });
    bridge.reported("activity=working");
    assert_eq!(bridge.reported("said="), "Deleted.");

    // Something slow, stopped.
    bridge.say("slow down", &[]);
    bridge.reported("activity=working");
    bridge.order(&Order::Stop);
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    assert_eq!(lines[0]["note"]["opened"]["agent"], "stand-in");
    let prompts: Vec<&Value> = lines
        .iter()
        .filter_map(|line| line.pointer("/sent/params/prompt"))
        .collect();
    assert_eq!(prompts.len(), 3);
    // The picture was given, and is not kept.
    assert_eq!(prompts[0][1]["type"], "image");
    assert!(prompts[0][1].get("data").is_none());
    assert!(lines.iter().any(
        |line| line.pointer("/got/result/configOptions/0/currentValue") == Some(&json!("fast"))
    ));
    assert!(lines
        .iter()
        .any(|line| line.pointer("/got/method") == Some(&json!("session/request_permission"))));
    assert!(lines
        .iter()
        .any(|line| line.pointer("/got/result/stopReason") == Some(&json!("cancelled"))));
    assert!(said(&lines).contains("Deleted."));
    assert!(lines.last().expect("a last line")["note"]
        .get("ended")
        .is_some());
}

#[test]
fn what_is_said_while_the_agent_works_reaches_it_at_its_next_step() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.say("steer through the parts", &[]);
    bridge.reported("activity=working");
    std::thread::sleep(Duration::from_millis(1500));
    bridge.say("use the 2020 folder", &[]);
    // Taken a step later, and the turn ends the step after: long before its eight steps.
    let last = bridge.reported("said=");
    assert_eq!(last, "Done reading.");
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let steered = lines
        .iter()
        .find(|line| line.pointer("/sent/method") == Some(&json!("_session/steering")))
        .expect("said into the turn");
    assert_eq!(
        steered.pointer("/sent/params/prompt/0/text"),
        Some(&json!("use the 2020 folder"))
    );
    assert!(lines
        .iter()
        .any(|line| line.pointer("/got/result/outcome") == Some(&json!("injected"))));
    // One turn: one prompt, one end, and the words taken in it.
    let prompts = lines
        .iter()
        .filter(|line| line.pointer("/sent/method") == Some(&json!("session/prompt")))
        .count();
    assert_eq!(prompts, 1);
    let said = said(&lines);
    assert!(said.contains("Taken at step "), "{said}");
    assert!(said.contains(": use the 2020 folder."), "{said}");
    let steps = lines
        .iter()
        .filter(|line| {
            line.pointer("/got/params/update/sessionUpdate") == Some(&json!("tool_call"))
        })
        .count();
    assert!(steps < 8, "{steps} steps");
}

#[test]
fn a_conversation_is_taken_up_again_from_its_log() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    bridge.say("First", &[]);
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);
    let before = logged(kept.path(), &conversation).len();

    let mut bridge = Running::start(kept.path(), &[RESUMES, &conversation]);
    assert_eq!(bridge.reported("session="), conversation);
    bridge.reported("activity=idle");
    bridge.say("Second", &[]);
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let after = &lines[before..];
    let loaded = after.iter().find_map(|line| {
        (line.pointer("/sent/method")? == "session/load").then(|| &line["sent"]["params"])
    });
    assert_eq!(loaded.expect("loaded")["sessionId"], "stand-in-1");
    // What the agent said again as it loaded is not kept twice.
    assert!(!said(after).contains("Said before."));
    assert!(said(after).contains("You said: Second"));
}

#[test]
fn an_earlier_conversation_is_listed_and_taken_up_in_the_open_one() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.order(&Order::Earlier("stand-in-0".to_owned()));
    // What is said while the earlier one is taken up is answered in it.
    bridge.say("And then?", &[]);
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let listed = lines
        .iter()
        .find_map(|line| line.pointer("/got/result/sessions")?.as_array());
    assert_eq!(listed.expect("its earlier conversations").len(), 3);
    let at = |wanted: &dyn Fn(&Value) -> bool| lines.iter().position(wanted).expect("in the log");
    let noted = at(&|line| line.pointer("/note/earlier/session") == Some(&json!("stand-in-0")));
    let again =
        at(&|line| line.pointer("/got/params/update/content/text") == Some(&json!("Said before.")));
    let prompted = at(&|line| {
        line.pointer("/sent/method") == Some(&json!("session/prompt"))
            && line.pointer("/sent/params/prompt/0/text") == Some(&json!("And then?"))
    });
    // The note comes first, then what was said before, said again and kept this time.
    assert!(
        noted < again && noted < prompted,
        "{noted} {again} {prompted}"
    );
    assert!(said(&lines).contains("You said: And then?"));
    // Taken up again after this, it is the earlier one the agent is asked for.
    assert_eq!(
        log::begun(&log::file(kept.path(), &conversation))
            .expect("begun")
            .session
            .as_deref(),
        Some("stand-in-0")
    );
}

#[test]
fn a_cleared_conversation_goes_on_as_a_new_one_of_the_agent_s() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &["stand-in"]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.say("First", &[]);
    bridge.reported("activity=finished");
    bridge.order(&Order::Fresh);
    // What is said while the new one is begun is answered in it.
    bridge.say("Start over", &[]);
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let at = |wanted: &dyn Fn(&Value) -> bool| lines.iter().position(wanted).expect("in the log");
    let noted = at(&|line| line.pointer("/note/fresh") == Some(&json!(true)));
    let begun = at(&|line| line.pointer("/got/result/sessionId") == Some(&json!("stand-in-2")));
    let answered = at(&|line| {
        line.pointer("/got/params/update/content/text") == Some(&json!("You said: Start over"))
    });
    // The note comes first, then the new one is begun, and what was said is answered in it.
    assert!(
        noted < begun && begun < answered,
        "{noted} {begun} {answered}"
    );
    // The one left is closed.
    let closed = at(&|line| line.pointer("/sent/method") == Some(&json!("session/close")));
    assert_eq!(lines[closed]["sent"]["params"]["sessionId"], "stand-in-1");
    assert!(closed > begun, "{closed} {begun}");
    // Taken up again after this, it is the new one the agent is asked for.
    assert_eq!(
        log::begun(&log::file(kept.path(), &conversation))
            .expect("begun")
            .session
            .as_deref(),
        Some("stand-in-2")
    );
}

#[test]
fn an_agent_that_can_t_be_started_ends_the_bridge_with_why() {
    let kept = kept();
    let bridge = Command::new(BRIDGE)
        .args(["nobody", KEEPS_IN])
        .arg(kept.path())
        .current_dir(kept.path())
        .stdin(Stdio::null())
        .output()
        .expect("the bridge ran");
    assert_eq!(bridge.status.code(), Some(1));
    let why = String::from_utf8_lossy(&bridge.stderr);
    assert!(
        why.contains("nobody is not one that can be started here"),
        "{why}"
    );
}
