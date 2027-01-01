//! The real bridge, started as a session starts it, with a stand-in agent in place of a real
//! one: the registry kept in its folder lists the stand-in as a package, and the runner on its
//! `PATH` is a script that starts the stand-in.

use northroom_bridge::order::Order;
use northroom_bridge::prepare::{Stands, SIGN_IN};
use northroom_bridge::{log, next, KEEPS_IN, PREPARES, RESUMES, SETS};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

const BRIDGE: &str = env!("CARGO_BIN_EXE_northroom-bridge");
const PATIENCE: Duration = Duration::from_secs(20);

/// Has the bridge's downloads go through nothing, so that no test reaches the network.
const OFFLINE: [(&str, &str); 2] = [("https_proxy", "http://127.0.0.1:9"), ("no_proxy", "")];

/// The stand-in agent's program, built beside the bridge's as an example.
fn stand_in() -> PathBuf {
    let built = Path::new(BRIDGE).parent().expect("the build's folder");
    let named = format!("stand-in-agent{}", std::env::consts::EXE_SUFFIX);
    built.join("examples").join(named)
}

/// A folder the bridge keeps its files in, with a registry that lists the stand-in, and a
/// folder with the runner that starts it.
fn kept() -> tempfile::TempDir {
    kept_for("")
}

/// The agent the stand-in goes by: the bridge starts only those it knows the source of.
const AGENT: &str = "gemini";

/// The package the bridge takes each agent from that the stand-in goes by.
fn package_of(id: &str) -> &'static str {
    match id {
        "claude-acp" => "@agentclientprotocol/claude-agent-acp",
        "codex-acp" => "@agentclientprotocol/codex-acp",
        _ => "@google/gemini-cli",
    }
}

/// `kept`, with the stand-in started with `set` before its command: variables it goes by.
fn kept_for(set: &str) -> tempfile::TempDir {
    kept_as(AGENT, set)
}

/// `kept_for`, with the stand-in listed by `id`.
fn kept_as(id: &str, set: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("folder");
    let arguments: &[&str] = if id == AGENT { &["--acp"] } else { &[] };
    let package = format!("{}@1.0.0", package_of(id));
    let registry = json!({ "agents": [{ "id": id, "name": "Stand-in", "version": "1.0.0",
        "distribution": { "npx": { "package": package, "args": arguments } } }] });
    fs::write(folder.path().join("registry.json"), registry.to_string()).expect("registry");
    let runners = folder.path().join("bin");
    fs::create_dir(&runners).expect("bin");
    // What follows the runner's own arguments and the package is the agent's. It starts only as
    // npm must be started: in a project of the bridge's, not in the session's folder, whose
    // settings and programs would be npm's then. It runs the package through the shell it is
    // given, as npm does, and by a `node` that is looked for by name. A package it installs runs
    // npm too, in its own folder.
    #[cfg(unix)]
    write_runnable(&runners.join("node"), "#!/bin/sh\nexec \"$@\"\n");
    #[cfg(unix)]
    write_runnable(
        &runners.join("npx"),
        &format!(
            "#!/bin/sh\n[ \"${{PWD##*/}}\" = no-project ] && [ -f package.json ] || exit 9\n\
             shift 2\nshell=$npm_config_script_shell\n\
             mkdir -p a-package\n\
             (cd a-package; npm_lifecycle_event=npx \"$shell\" -c 'pwd > installed-in')\n\
             {set} npm_lifecycle_event=npx exec \"$shell\" -c \"node '{}' $*\"\n",
            stand_in().display()
        ),
    );
    #[cfg(windows)]
    {
        let sets: String = set
            .split_whitespace()
            .map(|set| format!("set \"{set}\"\r\n"))
            .collect();
        let script = format!(
            "@echo off\r\nfor %%I in (.) do if not \"%%~nxI\"==\"no-project\" exit /b 9\r\n\
             if not exist package.json exit /b 9\r\n\
             {sets}\"{}\" %3 %4 %5 %6 %7 %8 %9\r\n",
            stand_in().display()
        );
        fs::write(runners.join("npx.cmd"), script).expect("the runner");
    }
    folder
}

/// Puts the stand-in for Codex's own program on the `PATH` of a bridge that keeps its files in
/// `kept`, where npm puts the one of the adapter it runs.
fn has_codex(kept: &Path) {
    let named = format!("stand-in-codex{}", std::env::consts::EXE_SUFFIX);
    let codex = stand_in().with_file_name(named);
    let bin = kept.join("bin");
    #[cfg(unix)]
    write_runnable(
        &bin.join("codex"),
        &format!("#!/bin/sh\nexec '{}' \"$@\"\n", codex.display()),
    );
    #[cfg(windows)]
    fs::write(
        bin.join("codex.cmd"),
        format!("@\"{}\" %*\r\n", codex.display()),
    )
    .expect("codex");
}

/// The file the stand-in says it waits to be signed in to in, by the folder it runs in: the
/// session's `folder`, or on Windows the one npm starts it in.
fn signing_in(kept: &Path, folder: &str) -> PathBuf {
    let folder = if cfg!(windows) { "no-project" } else { folder };
    kept.join(folder).join(".stand-in-signing-in")
}

/// The search path a bridge that keeps its files in `kept` is started with.
fn search_path(kept: &Path) -> std::ffi::OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::iter::once(kept.join("bin")).chain(std::env::split_paths(&path));
    std::env::join_paths(folders).expect("a path")
}

/// Whether the process whose number `file` holds is running.
fn runs(file: &Path) -> bool {
    let number = fs::read_to_string(file).expect("its number");
    let number = number.trim();
    #[cfg(unix)]
    let mut asked = Command::new("kill");
    #[cfg(unix)]
    asked.args(["-0", number]);
    #[cfg(windows)]
    let mut asked = Command::new("powershell.exe");
    #[cfg(windows)]
    asked.args(["-NoProfile", "-Command"]).arg(format!(
        "$null = Get-Process -Id {number} -ErrorAction Stop"
    ));
    asked.stderr(Stdio::null()).stdout(Stdio::null());
    asked.status().is_ok_and(|status| status.success())
}

/// Writes the program `script` at `file`, by a program of its own. Were it open here, what
/// another test starts at that moment would hold it too, and Linux runs no file that is held to
/// be written.
#[cfg(unix)]
fn write_runnable(file: &Path, script: &str) {
    let written = Command::new("/bin/sh")
        .args(["-c", r#"printf %s "$1" > "$0" && chmod 755 "$0""#])
        .arg(file)
        .arg(script)
        .status()
        .expect("a shell");
    assert!(written.success(), "a program to run");
}

/// A bridge running, what it is told written to it and what it reports read from it.
struct Running {
    child: Child,
    orders: ChildStdin,
    reports: Receiver<String>,
}

impl Running {
    fn start(kept: &Path, arguments: &[&str]) -> Self {
        Self::start_on(kept, arguments, &search_path(kept))
    }

    /// `start`, with `path` to look for programs on.
    fn start_on(kept: &Path, arguments: &[&str], path: &std::ffi::OsStr) -> Self {
        let mut child = Command::new(BRIDGE)
            .args(arguments)
            .args([KEEPS_IN.as_ref(), kept.as_os_str()])
            .env("PATH", path)
            .envs(OFFLINE)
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
fn codex_is_called_in_its_conversation_through_its_adapter() {
    let kept = kept_as("codex-acp", "");
    has_codex(kept.path());
    let mut bridge = Running::start(kept.path(), &["codex-acp"]);
    let conversation = bridge.reported("session=");
    // Everything the log says of the voice, once it says `last`.
    let voice = |last: &Value| {
        let until = std::time::Instant::now() + PATIENCE;
        loop {
            let lines = logged(kept.path(), &conversation);
            let voice = |line: &Value| line.pointer("/note/voice").cloned();
            let said: Vec<Value> = lines.iter().filter_map(voice).collect();
            if said.last() == Some(last) {
                return said;
            }
            assert!(std::time::Instant::now() < until, "{last} in {said:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    voice(&json!({ "offers": true }));
    bridge.order(&Order::Call {
        id: "c-1".to_owned(),
        offer: "v=0\r\n".to_owned(),
    });
    bridge.reported("activity=working");
    bridge.reported("activity=finished");
    voice(&json!({ "said": "Any time." }));
    bridge.order(&Order::HangUp("c-1".to_owned()));
    let over = json!({ "call": "c-1", "over": "" });
    let said = [
        json!({ "offers": true }),
        json!({ "call": "c-1", "answer": "answer to v=0\r\n" }),
        json!({ "hears": " Hello" }),
        json!({ "you": "Hello" }),
        json!({ "hears": " Thanks" }),
        json!({ "you": "Thanks" }),
        json!({ "says": " Any" }),
        json!({ "says": " time." }),
        json!({ "said": "Any time." }),
        over.clone(),
    ];
    assert_eq!(voice(&over), said);
    assert_eq!(bridge.end(), 0);
    // The adapter had the answer to its own request, and none of the bridge's.
    let folder = if cfg!(windows) { "no-project" } else { "" };
    let answered = kept.path().join(folder).join("codex-answered");
    let answered = fs::read_to_string(answered).expect("its answers");
    assert_eq!(answered.trim(), r#"{"id":1,"result":{}}"#);
}

#[test]
fn an_agent_that_wants_a_sign_in_first_is_signed_in_to() {
    let kept = kept_for("STAND_IN_SIGNS_IN=1");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
fn a_person_with_only_a_phone_signs_in_by_a_page_and_a_code_and_is_answered() {
    let kept = kept_for("STAND_IN_SIGNS_IN=several");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.say("Hello", &[]);
    assert_eq!(bridge.reported("question="), "Sign in");
    bridge.reported("activity=needs-you");
    bridge.order(&Order::SignIn("chat-gpt-device-code".to_owned()));
    bridge.reported("activity=working");
    // What was said before it is answered once they have signed in.
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);
    let lines = logged(kept.path(), &conversation);
    let page = lines.iter().find_map(|line| line.pointer("/note/page"));
    let about = "Sign in to ChatGPT and enter this code: AB12-CD345";
    assert_eq!(
        page,
        Some(&json!({ "url": "https://stand-in.example/device", "about": about }))
    );
}

/// What the log's notes of `lines` say of signing in, a line of each after the other.
fn says(lines: &[Value]) -> Vec<&str> {
    let notes = lines
        .iter()
        .filter_map(|line| line.pointer("/note/says")?.as_array());
    notes.flatten().filter_map(Value::as_str).collect()
}

#[test]
fn what_an_agent_says_beside_the_protocol_as_it_signs_the_person_in_is_shown() {
    let kept = kept_for("STAND_IN_SIGNS_IN=1");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.say("Hello", &[]);
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    assert_eq!(bridge.end(), 0);
    let lines = logged(kept.path(), &conversation);
    assert_eq!(
        says(&lines),
        [
            "To sign in, open this URL in your browser:",
            "https://stand-in.example/device?user_code=AB12-CD345"
        ]
    );
}

#[test]
fn the_code_an_agent_s_program_asks_for_is_typed_to_it_and_kept_nowhere() {
    let kept = kept_for("STAND_IN_SIGNS_IN=program STAND_IN_SIGN_IN_ASKS=1");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.say("Hello", &[]);
    let answers = |bridge: &mut Running, code: &str| {
        assert_eq!(bridge.reported("question="), "Sign in");
        bridge.order(&Order::SignIn("claude-ai-login".to_owned()));
        assert_eq!(
            bridge.reported("question="),
            "Paste code here if prompted >"
        );
        bridge.reported("activity=needs-you");
        let asks = logged(kept.path(), &conversation)
            .iter()
            .rev()
            .find_map(|line| {
                let form = line.pointer("/got/method") == Some(&json!("elicitation/create"));
                form.then(|| line["got"]["id"].clone())
            });
        bridge.order(&Order::Reply {
            request: asks.expect("asked"),
            content: Some(json!({ "answer": code })),
        });
    };
    // One it does not take is said so in its words, and the ways are listed again.
    answers(&mut bridge, "another-code");
    answers(&mut bridge, "the-code");
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    bridge.reported("activity=finished");
    bridge.end();

    let lines = logged(kept.path(), &conversation);
    let once = [
        "Opening browser to sign in…",
        "If the browser didn't open, visit:",
        "https://stand-in.example/authorize?code=true&from_afar=true",
    ];
    assert_eq!(says(&lines), [once, once].concat());
    assert!(lines.iter().any(|line| line.pointer("/note/error/text")
        == Some(&json!("Login failed: the stand-in does not know that code"))));
    let log = fs::read_to_string(log::file(kept.path(), &conversation)).expect("the log");
    assert!(!log.contains("another-code") && !log.contains("the-code"));
}

#[test]
fn an_agent_that_opens_nothing_signed_out_is_started_again_once_its_program_signed_them_in() {
    let kept = kept_for("STAND_IN_SIGNS_IN=program-first");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.say("Hello", &[]);
    assert_eq!(bridge.reported("question="), "Sign in");
    bridge.order(&Order::SignIn("claude-ai-login".to_owned()));
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    assert_eq!(bridge.end(), 0);
    let lines = logged(kept.path(), &conversation);
    let sent = |method: &str| {
        let sent = |line: &&Value| line.pointer("/sent/method") == Some(&json!(method));
        lines.iter().filter(sent).count()
    };
    assert_eq!((sent("initialize"), sent("session/prompt")), (2, 1));
}

#[test]
fn an_agent_whose_sign_in_is_its_own_program_is_signed_in_to_from_the_conversation() {
    // As Claude's adapter is: a conversation opens signed out, what is said in it is refused,
    // and the ways of signing in are the agent's program to run. Before, the person was told
    // to sign in in a terminal and reopen the session (2026-12-21).
    let kept = kept_for("STAND_IN_SIGNS_IN=program");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.say("Hello", &[]);
    assert_eq!(bridge.reported("question="), "Sign in");
    bridge.reported("activity=needs-you");

    // The way that fails says why, and the ways are listed again.
    bridge.order(&Order::SignIn("console-login".to_owned()));
    bridge.reported("activity=working");
    assert_eq!(bridge.reported("question="), "Sign in");
    bridge.reported("activity=needs-you");

    // The way that signs in: what was said is answered, with nothing said twice.
    bridge.order(&Order::SignIn("claude-ai-login".to_owned()));
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    bridge.reported("activity=finished");
    bridge.end();

    let lines = logged(kept.path(), &conversation);
    let at = |wanted: &dyn Fn(&Value) -> bool| lines.iter().position(wanted).expect("logged");
    let ways = lines
        .iter()
        .find_map(|line| line.pointer("/note/sign-in/ways"))
        .expect("the ways are noted");
    assert_eq!(
        ways,
        &json!([
            { "id": "claude-ai-login", "name": "Claude Subscription",
              "about": "Use Claude subscription" },
            { "id": "console-login", "name": "Anthropic Console",
              "about": "Use Anthropic Console (API usage billing)" },
        ])
    );
    let refused = at(&|line| line.pointer("/got/error/code") == Some(&json!(-32000)));
    let failed = at(&|line| {
        line.pointer("/note/error/text")
            == Some(&json!(
                "Login failed: the stand-in takes no Console account"
            ))
    });
    let noted = at(&|line| line.pointer("/note/signing-in") == Some(&json!("Claude Subscription")));
    let closed = at(&|line| line.pointer("/sent/method") == Some(&json!("session/close")));
    assert!(refused < failed && failed < noted && noted < closed);
    // The person said it once, and nothing tells them to open a terminal.
    let prompts = lines
        .iter()
        .filter(|line| line.pointer("/sent/method") == Some(&json!("session/prompt")));
    assert_eq!(prompts.count(), 1);
    assert!(lines.iter().all(|line| {
        let text = line.pointer("/note/error/text").and_then(Value::as_str);
        !text.unwrap_or("").contains("terminal")
    }));
    // The agent was asked to sign nobody in: its program did.
    assert!(lines
        .iter()
        .all(|line| line.pointer("/sent/method") != Some(&json!("authenticate"))));
}

#[test]
fn a_sign_in_that_waits_on_the_browser_is_stopped_from_the_conversation_and_ends_with_it() {
    let kept = kept_for("STAND_IN_SIGNS_IN=program STAND_IN_SIGN_IN_WAITS=1");
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    bridge.say("Hello", &[]);
    bridge.reported("activity=needs-you");
    bridge.order(&Order::SignIn("claude-ai-login".to_owned()));
    bridge.reported("activity=working");
    // Stopped, the ways are listed again.
    bridge.order(&Order::Stop);
    assert_eq!(bridge.reported("question="), "Sign in");
    // One still waiting as the session ends is ended with it. The program says which process it is
    // as it begins to wait, which may be before the bridge is heard to say that it works.
    let file = signing_in(kept.path(), "");
    let _ = fs::remove_file(&file);
    bridge.order(&Order::SignIn("claude-ai-login".to_owned()));
    bridge.reported("activity=working");
    let waits = |until: &dyn Fn() -> bool| {
        let tries = (0..200).take_while(|_| {
            std::thread::sleep(Duration::from_millis(50));
            !until()
        });
        assert!(tries.count() < 200, "waited ten seconds");
    };
    waits(&|| fs::read_to_string(&file).is_ok_and(|number| !number.is_empty()) && runs(&file));
    bridge.end();
    waits(&|| !runs(&file));
    let lines = logged(kept.path(), &conversation);
    let stopped = lines.iter().filter(|line| {
        line.pointer("/note/error/text") == Some(&json!("The sign-in was stopped."))
    });
    assert_eq!(stopped.count(), 1);
    assert!(!kept.path().join(".stand-in-signed-in").exists());
}

#[test]
fn questions_are_answered_through_the_bridge_and_the_session_is_named() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
    assert!(lines[0]["note"]["opened"].get("sets").is_none());
    assert_eq!(lines[0]["note"]["opened"]["agent"], AGENT);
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
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
    // The one left is closed.
    let closed = at(&|line| line.pointer("/sent/method") == Some(&json!("session/close")));
    assert_eq!(lines[closed]["sent"]["params"]["sessionId"], "stand-in-1");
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
    let mut bridge = Running::start(kept.path(), &[AGENT]);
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
fn a_conversation_goes_back_to_before_something_said_and_on_from_there() {
    let kept = kept();
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    for said in ["Paint the hall", "Paint it green", "Paint it pinned"] {
        bridge.say(said, &[]);
        bridge.reported("activity=finished");
    }
    let lines = logged(kept.path(), &conversation);
    // The agent named a place before each thing said after the first, which the log notes
    // with the request that said it.
    let places: Vec<(&Value, &Value)> = lines
        .iter()
        .filter_map(|line| {
            Some((
                line.pointer("/note/back/to")?,
                line.pointer("/note/back/said")?,
            ))
        })
        .collect();
    let said_by = |text: &str| {
        let said = lines
            .iter()
            .find(|line| line.pointer("/sent/params/prompt/0/text") == Some(&json!(text)));
        said.expect("said")["sent"]["id"].clone()
    };
    assert_eq!(
        places,
        [
            (&json!("before:turn-2"), &said_by("Paint it green")),
            (&json!("before:turn-3"), &said_by("Paint it pinned")),
        ]
    );

    // It goes back to before the second, and what is said meanwhile is said from there.
    bridge.order(&Order::Back("before:turn-2".to_owned()));
    bridge.say("recall", &[]);
    bridge.reported("activity=finished");
    // One it does not go back to leaves the conversation as it was, and says why.
    bridge.say("Paint it pinned", &[]);
    bridge.reported("activity=finished");
    bridge.order(&Order::Back("before:turn-3".to_owned()));
    bridge.say("recall", &[]);
    bridge.reported("activity=finished");
    // A bridge that noted something its agent refused ends saying so, as it does for a turn
    // that failed.
    bridge.end();

    let lines = logged(kept.path(), &conversation);
    let recalled: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.pointer("/got/params/update/content/text")?.as_str())
        .filter(|said| said.contains("Before this"))
        .collect();
    assert_eq!(
        recalled,
        [
            "Before this you said: Paint the hall.",
            "Before this you said: Paint the hall; recall; Paint it pinned.",
        ]
    );
    let refused = lines
        .iter()
        .filter_map(|line| line.pointer("/note/error/text")?.as_str());
    assert_eq!(refused.filter(|why| why.contains("not rewound")).count(), 1);
}

#[test]
fn a_conversation_starts_with_the_options_it_was_asked_to_and_again_when_taken_up() {
    let kept = kept();
    let starts_with = [SETS, "model=fast", SETS, "effort=high"];
    let mut bridge = Running::start(kept.path(), &[&[AGENT][..], &starts_with].concat());
    let conversation = bridge.reported("session=");
    // Said at once: it waits until the options are set, and is answered with them.
    bridge.say("First", &[]);
    assert_eq!(
        bridge.reported("said="),
        "You said: First (0 pictures, 0 links, fast model, high effort)"
    );
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);
    let before = logged(kept.path(), &conversation).len();

    // Taken up again, the agent is in its usual options until it is told again.
    let resumed = [&[RESUMES, conversation.as_str()][..], &starts_with].concat();
    let mut bridge = Running::start(kept.path(), &resumed);
    assert_eq!(bridge.reported("session="), conversation);
    bridge.say("Second", &[]);
    assert_eq!(
        bridge.reported("said="),
        "You said: Second (0 pictures, 0 links, fast model, high effort)"
    );
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 0);

    let lines = logged(kept.path(), &conversation);
    let sets_of = |lines: &[Value]| -> Vec<(Value, Value)> {
        let set = |line: &Value| {
            let sent = line.get("sent")?;
            (sent["method"] == "session/set_config_option").then(|| {
                (
                    sent["params"]["configId"].clone(),
                    sent["params"]["value"].clone(),
                )
            })
        };
        lines.iter().filter_map(set).collect()
    };
    let asked = [
        (json!("model"), json!("fast")),
        (json!("effort"), json!("high")),
    ];
    assert_eq!(sets_of(&lines[..before]), asked);
    assert_eq!(sets_of(&lines[before..]), asked);
    // The log says so from its first line on, before the agent is there to.
    for opened in [&lines[0], &lines[before]] {
        let sets = &opened["note"]["opened"]["sets"];
        assert_eq!(*sets, json!({ "model": "fast", "effort": "high" }));
    }
}

#[test]
fn an_option_the_agent_can_t_start_with_ends_the_bridge_with_why() {
    let kept = kept();
    let mut bridge = Command::new(BRIDGE)
        .args([AGENT, SETS, "model=best", KEEPS_IN])
        .arg(kept.path())
        .env("PATH", search_path(kept.path()))
        .current_dir(kept.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the bridge starts");
    // What it is told through stays open, as a session's does: it ends by itself.
    let _orders = bridge.stdin.take();
    let bridge = bridge.wait_with_output().expect("the bridge ran");
    assert_eq!(bridge.status.code(), Some(1));
    let why = String::from_utf8_lossy(&bridge.stderr);
    assert!(
        why.contains("The agent can't start with model set to best: No such model."),
        "{why}"
    );
    // An option not said in full starts nothing.
    let unsaid = Command::new(BRIDGE)
        .args([AGENT, SETS, "model", KEEPS_IN])
        .arg(kept.path())
        .stdin(Stdio::null())
        .output()
        .expect("the bridge ran");
    assert_eq!(unsaid.status.code(), Some(2));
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

/// A folder the bridge keeps its files in, whose registry lists the stand-in, by `id`, as a
/// program of its own for this computer (`listed_at`).
fn kept_as_program() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("folder");
    listed_at(folder.path(), "1.0.0", "stand-in.zip");
    folder
}

/// The id the registry kept in `kept_as_program` lists the stand-in by.
const PROGRAM_ID: &str = "opencode";
/// Where the bridge takes that one's program from. No test reaches it (`OFFLINE`).
const PROGRAMS: &str = "https://github.com/anomalyco/opencode/releases/download";

/// Has the registry kept in `kept` list the stand-in at `version`, fetched as `archive`: an
/// update of the registry's.
fn listed_at(kept: &Path, version: &str, archive: &str) {
    let platform = northroom_bridge::registry::platform().expect("a platform the registry lists");
    let registry = json!({ "agents": [{ "id": PROGRAM_ID, "name": "Stand-in", "version": version,
        "distribution": { "binary": { platform: {
            "archive": format!("{PROGRAMS}/v{version}/{archive}"), "args": ["acp"], "sha256": "00",
            "cmd": format!("./stand-in-agent{}", std::env::consts::EXE_SUFFIX) } } } }] });
    fs::write(kept.join("registry.json"), registry.to_string()).expect("registry");
}

/// The stand-in put in `kept` as the version `version` of the agent's program, as a bridge
/// fetches one; where it is.
fn fetched(kept: &Path, version: &str) -> PathBuf {
    let folder = kept.join("programs").join(PROGRAM_ID).join(version);
    fs::create_dir_all(&folder).expect("the version's folder");
    let program = folder.join(stand_in().file_name().expect("its name"));
    fs::copy(stand_in(), &program).expect("the program");
    program
}

/// The versions of the agent's program kept in `kept`, by name.
fn versions(kept: &Path) -> Vec<String> {
    let folder = kept.join("programs").join(PROGRAM_ID);
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("the versions")
        .map(|entry| {
            entry
                .expect("a version")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// What the log of `conversation` has at `place` in a line of it, when one does.
fn noted(kept: &Path, conversation: &str, place: &str) -> Option<Value> {
    let lines = logged(kept, conversation);
    lines.iter().find_map(|line| line.pointer(place).cloned())
}

/// Waits until `true_now` is, which is that `what`.
fn until(what: &str, true_now: impl Fn() -> bool) {
    let begun = std::time::Instant::now();
    while !true_now() {
        assert!(begun.elapsed() < PATIENCE, "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Has bridges in `kept` download with a `curl` that gives the stand-in, packed, for any
/// address, once the file `arrives` is there; the sum of what it gives. On Windows the bridge
/// runs the system's own `curl` and no other, so nothing stands in for it there.
#[cfg(unix)]
fn downloads(kept: &Path) -> String {
    use sha2::{Digest, Sha256};
    let packed = kept.join("packed.tar.gz");
    let built = stand_in();
    let tar = Command::new("tar")
        .arg("-czf")
        .arg(&packed)
        .arg("-C")
        .arg(built.parent().expect("the examples"))
        .arg("stand-in-agent")
        .status();
    assert!(tar.expect("tar ran").success());
    let bin = kept.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let curl = bin.join("curl");
    let script = format!(
        "#!/bin/sh\nfor at; do [ \"$before\" = --output ] && to=$at; before=$at; done\n\
         touch '{here}/asked'\nuntil [ -e '{here}/arrives' ]; do sleep 0.02; done\n\
         exec cp '{here}/packed.tar.gz' \"$to\"\n",
        here = kept.display()
    );
    write_runnable(&curl, &script);
    let sum = Sha256::digest(fs::read(&packed).expect("packed"));
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `listed_at`, with what `downloads` gives, whose sum is `sum`.
#[cfg(unix)]
fn listed_to_download(kept: &Path, version: &str, sum: &str) {
    listed_at(kept, version, "stand-in.tar.gz");
    let file = kept.join("registry.json");
    let registry = fs::read_to_string(&file).expect("registry");
    let summed = registry.replace(r#""sha256":"00""#, &format!(r#""sha256":"{sum}""#));
    assert_ne!(registry, summed);
    fs::write(&file, summed).expect("registry");
}

#[cfg(unix)]
#[test]
fn a_session_never_waits_for_an_update_and_the_one_after_it_has_it() {
    let kept = kept_as_program();
    let kept = kept.path();
    fetched(kept, "1.0.0");
    let sum = downloads(kept);
    let mut before = Running::start(kept, &[PROGRAM_ID]);
    before.reported("activity=idle");
    // The registry lists 2.0.0, whose download has not ended: a session opens and answers.
    listed_to_download(kept, "2.0.0", &sum);
    let mut session = Running::start(kept, &[PROGRAM_ID]);
    let conversation = session.reported("session=");
    session.reported("activity=idle");
    until("the download began", || kept.join("asked").exists());
    session.say("Hello", &[]);
    assert!(session.reported("said=").starts_with("You said: Hello"));
    assert!(!versions(kept).contains(&"2.0.0".to_owned()));
    // It ends, and the version is there whole, beside the one the sessions run.
    fs::write(kept.join("arrives"), "").expect("arrives");
    until("2.0.0 is there", || {
        versions(kept) == ["1.0.0".to_owned(), "2.0.0".to_owned()]
    });
    assert_eq!(noted(kept, &conversation, "/note/not-updated"), None);
    // The next session runs it: with the others ended, nothing uses 1.0.0 any more.
    let next = Running::start(kept, &[PROGRAM_ID]);
    next.reported("activity=idle");
    before.say("Still here?", &[]);
    assert!(before
        .reported("said=")
        .starts_with("You said: Still here?"));
    assert_eq!(before.end(), 0);
    assert_eq!(session.end(), 0);
    let tidied = northroom_bridge::tidy::tidy(kept, &std::collections::HashSet::new());
    let programs = tidied.expect("tidied").programs;
    assert_eq!(programs, [format!("{PROGRAM_ID}/1.0.0")]);
    assert_eq!(next.end(), 0);
}

#[cfg(unix)]
#[test]
fn the_first_session_of_an_agent_waits_for_its_program_and_hears_what_was_said_meanwhile() {
    let kept = kept_as_program();
    let kept = kept.path();
    let sum = downloads(kept);
    listed_to_download(kept, "1.0.0", &sum);
    let mut session = Running::start(kept, &[PROGRAM_ID]);
    session.reported("session=");
    until("the download began", || kept.join("asked").exists());
    session.say("Hello", &[]);
    fs::write(kept.join("arrives"), "").expect("arrives");
    assert!(session.reported("said=").starts_with("You said: Hello"));
    assert_eq!(session.end(), 0);
    assert_eq!(versions(kept), ["1.0.0"]);
}

#[test]
fn an_agent_with_no_version_here_that_can_t_be_fetched_ends_the_bridge_with_why() {
    let kept = kept_as_program();
    let kept = kept.path();
    let session = Running::start(kept, &[PROGRAM_ID]);
    let conversation = session.reported("session=");
    session.reported("activity=finished");
    assert_eq!(session.end(), 1);
    let why = noted(kept, &conversation, "/note/error/text").expect("noted");
    assert!(why
        .as_str()
        .expect("words")
        .contains("could not be fetched"));
}

#[test]
fn a_tidy_keeps_what_a_session_started_before_an_update_still_uses() {
    use northroom_bridge::tidy;
    use std::collections::HashSet;
    let kept = kept_as_program();
    let kept = kept.path();
    // Before the update a session starts with version 1.0.0 of the agent's program.
    fetched(kept, "1.0.0");
    let mut session = Running::start(kept, &[PROGRAM_ID]);
    let live = session.reported("session=");
    session.reported("activity=idle");
    // Another runs 0.8.0 under a bridge that knows nothing of tidying: its program, holding
    // its log open, with no bridge of this version's around it.
    let older = fetched(kept, "0.8.0");
    let older_log = log::file(kept, "older-bridge");
    fs::write(&older_log, "{}\n").expect("its log");
    #[cfg(unix)]
    let mut runs_it = Command::new("/bin/sh");
    #[cfg(unix)]
    runs_it
        .args(["-c", r#"exec "$0" 3>>"$1""#])
        .arg(&older)
        .arg(&older_log);
    // Windows is asked of the log and not of who has it open, so there this holds it.
    #[cfg(windows)]
    let mut runs_it = Command::new(&older);
    #[cfg(windows)]
    let held = fs::File::options().append(true).open(&older_log);
    let mut older = runs_it
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the older session runs");
    // It answers once it runs, its log open.
    let mut asks = older.stdin.take().expect("its input");
    writeln!(
        asks,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#
    )
    .expect("asked");
    let mut answer = String::new();
    BufReader::new(older.stdout.take().expect("its output"))
        .read_line(&mut answer)
        .expect("answered");
    assert!(answer.contains(r#""id":1"#), "{answer}");
    // The update: the registry lists 1.1.0, which is fetched; 0.9.0 is one an earlier update
    // left. A session that ended by itself left its log, and another is to be taken up again
    // at its next start.
    listed_at(kept, "1.1.0", "stand-in.zip");
    fetched(kept, "1.1.0");
    fetched(kept, "0.9.0");
    for id in ["ended-by-itself", "taken-up-next"] {
        fs::write(log::file(kept, id), "{}\n").expect("a log");
    }
    let named = HashSet::from(["taken-up-next".to_owned()]);
    let tidied = tidy::tidy(kept, &named).expect("tidied");
    assert_eq!(tidied.logs, ["ended-by-itself"]);
    assert_eq!(tidied.programs, [format!("{PROGRAM_ID}/0.9.0")]);
    assert_eq!(versions(kept), ["0.8.0", "1.0.0", "1.1.0"]);
    assert!(log::file(kept, &live).exists() && older_log.exists());
    // The session started before the update goes on as it was.
    session.say("Hello", &[]);
    assert!(session.reported("said=").starts_with("You said: Hello"));
    session.reported("activity=finished");
    // Once both have ended, what they used goes at the next tidy.
    assert_eq!(session.end(), 0);
    drop(asks);
    older.kill().expect("the older session ends");
    older.wait().expect("ended");
    #[cfg(windows)]
    drop(held);
    let tidied = tidy::tidy(kept, &named).expect("tidied");
    let mut logs = tidied.logs.clone();
    logs.sort();
    let mut expected = vec![live.clone(), "older-bridge".to_owned()];
    expected.sort();
    assert_eq!(logs, expected);
    assert_eq!(versions(kept), ["1.1.0"]);
    assert!(log::file(kept, "taken-up-next").exists());
}

#[test]
fn a_bridge_fetching_a_new_version_first_takes_out_the_old_ones_nothing_runs() {
    let kept = kept_as_program();
    let kept = kept.path();
    fetched(kept, "1.0.0");
    let mut session = Running::start(kept, &[PROGRAM_ID]);
    session.reported("session=");
    session.reported("activity=idle");
    fetched(kept, "0.9.0");
    // The registry lists 2.0.0, which can't be fetched here. The next session starts all the
    // same, on the version that is here, and its log says what the bridge took out first and
    // why it is not up to date.
    listed_at(kept, "2.0.0", "stand-in.zip");
    let next = Running::start(kept, &[PROGRAM_ID]);
    let conversation = next.reported("session=");
    next.reported("activity=idle");
    until("the update failed", || {
        noted(kept, &conversation, "/note/not-updated").is_some()
    });
    let tidied = noted(kept, &conversation, "/note/tidied").expect("noted");
    assert_eq!(tidied["programs"], json!([format!("{PROGRAM_ID}/0.9.0")]));
    assert_eq!(next.end(), 0);
    assert_eq!(versions(kept), ["1.0.0"]);
    session.say("Hello", &[]);
    assert!(session.reported("said=").starts_with("You said: Hello"));
    assert_eq!(session.end(), 0);
}

/// A bridge that stopped while it kept an agent's settings holds up no other, and what is picked
/// meanwhile outlives the program it was picked in.
#[test]
fn conversations_go_on_and_carry_the_model_while_a_stopped_bridge_holds_the_settings() {
    let kept = kept();
    let converse = || {
        let mut bridge = Running::start(kept.path(), &[AGENT]);
        let conversation = bridge.reported("session=");
        bridge.say("Hello", &[]);
        bridge.reported("said=");
        bridge.end();
        logged(kept.path(), &conversation)
    };
    converse();
    let opened = next::read(kept.path(), AGENT).opens;
    let options = opened["configOptions"].as_array().expect("options");
    let model = options.iter().find(|option| option["category"] == "model");
    let model = model.expect("a model");
    let values = model["options"].as_array().expect("models").iter();
    let other = values
        .filter_map(|model| model["value"].as_str())
        .find(|value| *value != model["currentValue"])
        .expect("another");

    let lock = kept.path().join(format!("next/{AGENT}.lock"));
    let held = fs::File::open(lock).expect("the lock");
    held.lock().expect("held");
    let id = model["id"].as_str().expect("its id");
    next::pick(kept.path(), AGENT, id, other).expect("taken");
    let lines = converse();
    let mut sets = lines.iter().filter_map(|line| line.pointer("/sent/params"));
    assert!(sets.any(|set| set["configId"] == id && set["value"] == other));
    drop(held);
    assert_eq!(next::read(kept.path(), AGENT).picked["model"], other);
}

/// A bridge getting an agent ready, and how it says the agent stands.
struct Preparing {
    child: Child,
    orders: Option<ChildStdin>,
    stands: Receiver<Stands>,
}

impl Preparing {
    fn start(kept: &Path, agent: &str) -> Self {
        let mut child = Command::new(BRIDGE)
            .args([PREPARES, agent, KEEPS_IN])
            .arg(kept)
            .env("PATH", search_path(kept))
            .envs(OFFLINE)
            .current_dir(kept)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the bridge starts");
        let said = child.stdout.take().expect("its output");
        let (says, stands) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(said).lines().map_while(Result::ok) {
                let _ = says.send(Stands::read(&line).expect("a line that says how it stands"));
            }
        });
        Self {
            orders: child.stdin.take(),
            child,
            stands,
        }
    }

    fn sign_in(&mut self) {
        writeln!(self.orders.as_mut().expect("its input"), "{SIGN_IN}").expect("asked");
    }

    /// How it stands next, but for what is being got.
    fn next(&self) -> Stands {
        loop {
            match self.stands.recv_timeout(PATIENCE).expect("how it stands") {
                Stands::Getting(_) => {}
                stands => return stands,
            }
        }
    }

    fn status(mut self) -> Option<i32> {
        self.child.wait().expect("it ended").code()
    }
}

#[test]
fn an_agent_that_wants_nothing_is_ready_and_the_first_session_knows_what_it_starts_with() {
    let kept = kept();
    let preparing = Preparing::start(kept.path(), AGENT);
    assert_eq!(preparing.next(), Stands::Ready);
    assert_eq!(preparing.status(), Some(0));
    // The box a session begins in names the model before there was a session.
    let next = next::read(kept.path(), AGENT);
    assert_ne!(next.kept(), next::Next::default().kept());
    // There is no conversation to list.
    let logs = fs::read_dir(log::folder(kept.path())).map_or(0, Iterator::count);
    assert_eq!(logs, 0);
}

#[test]
fn a_person_is_signed_in_to_an_agent_only_once_they_ask() {
    // One way of it, which a session takes unasked: here it would open the browser of someone who
    // is still picking their folder.
    let kept = kept_for("STAND_IN_SIGNS_IN=1");
    let mut preparing = Preparing::start(kept.path(), AGENT);
    assert_eq!(preparing.next(), Stands::SignedOut { why: None });
    let waited = preparing.stands.recv_timeout(Duration::from_millis(400));
    assert!(waited.is_err(), "{waited:?}");
    preparing.sign_in();
    assert_eq!(preparing.next(), Stands::SigningIn { said: None });
    assert_eq!(preparing.next(), Stands::Ready);
    assert_eq!(preparing.status(), Some(0));
}

#[test]
fn an_agent_that_opens_signed_out_is_found_to_be_and_its_program_signs_the_person_in() {
    // Claude's opens a conversation either way, and would say so only once something was said.
    let kept = kept_as("claude-acp", "STAND_IN_SIGNS_IN=program");
    let mut preparing = Preparing::start(kept.path(), "claude-acp");
    assert_eq!(preparing.next(), Stands::SignedOut { why: None });
    preparing.sign_in();
    assert_eq!(preparing.next(), Stands::SigningIn { said: None });
    assert_eq!(preparing.next(), Stands::Ready);
    assert_eq!(preparing.status(), Some(0));
    // Signed in already, there is nothing to ask the next time.
    let again = Preparing::start(kept.path(), "claude-acp");
    assert_eq!(again.next(), Stands::Ready);
}

#[test]
fn a_bridge_getting_an_agent_ready_ends_what_it_started_when_the_app_goes() {
    let set = "STAND_IN_SIGNS_IN=program STAND_IN_SIGN_IN_WAITS=1";
    let kept = kept_as("claude-acp", set);
    let mut preparing = Preparing::start(kept.path(), "claude-acp");
    assert_eq!(preparing.next(), Stands::SignedOut { why: None });
    preparing.sign_in();
    assert_eq!(preparing.next(), Stands::SigningIn { said: None });
    // What the program says is passed on: it may be a code to type.
    let said = Some("Opening browser to sign in…".to_owned());
    assert_eq!(preparing.next(), Stands::SigningIn { said });
    let file = signing_in(kept.path(), "preparing");
    until("the sign-in waits", || {
        fs::read_to_string(&file).is_ok_and(|number| !number.is_empty())
    });
    assert!(runs(&file));
    drop(preparing.orders.take());
    preparing.status();
    until("the sign-in is ended", || !runs(&file));
}

#[test]
fn an_agent_that_can_t_be_got_ready_says_why() {
    let kept = kept();
    let preparing = Preparing::start(kept.path(), "nobody");
    let Stands::Failed(why) = preparing.next() else {
        panic!("it was got ready");
    };
    assert!(
        why.contains("nobody is not one that can be started here"),
        "{why}"
    );
    assert_eq!(preparing.status(), Some(1));
}

#[test]
fn an_agent_starts_in_a_folder_with_settings_of_its_own_once_the_person_trusts_it() {
    let kept = kept();
    fs::create_dir(kept.path().join(".claude")).expect("folder");
    let settings = kept.path().join(".claude/settings.json");
    fs::write(&settings, r#"{"hooks":{"SessionStart":[]}}"#).expect("settings");
    let answer = |option: &str| Order::Answer {
        request: json!("northroom-trust"),
        option: Some(option.to_owned()),
    };
    let sent = |lines: &[Value], method: &str| {
        let mut sent = lines
            .iter()
            .filter_map(|line| line.pointer("/sent/method")?.as_str());
        sent.any(|sent| sent == method)
    };

    // Not trusted, no agent was started: it was not even said hello to.
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    assert!(bridge.reported("allow=").starts_with("Trust "));
    bridge.reported("activity=needs-you");
    bridge.order(&answer("leave"));
    bridge.reported("activity=finished");
    assert_eq!(bridge.end(), 1);
    let lines = logged(kept.path(), &conversation);
    assert!(!sent(&lines, "initialize"));
    let why = lines
        .iter()
        .find_map(|line| line.pointer("/note/error/text"));
    assert_eq!(
        why,
        Some(&json!(
            "The agent was not started: this folder is not trusted."
        ))
    );

    // Trusted, it starts, and takes what was said while the question stood.
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    bridge.reported("allow=");
    bridge.say("Hello", &[]);
    bridge.order(&answer("trust"));
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    assert_eq!(bridge.end(), 0);

    // The next one in it is not asked about.
    let bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.reported("activity=idle");
    assert_eq!(bridge.end(), 0);
    let lines = logged(kept.path(), &conversation);
    assert!(sent(&lines, "session/new"));
    assert!(lines.iter().all(|line| line
        .pointer("/got/method")
        .is_none_or(|method| method != "session/request_permission")));
}

/// A question can stand for days, and what is trusted is what it showed.
#[test]
fn settings_that_change_while_the_question_stands_are_asked_about_in_turn() {
    let kept = kept();
    let settings = kept.path().join("opencode.json");
    fs::write(&settings, r#"{"mcp":{"x":{}}}"#).expect("settings");
    let trust = Order::Answer {
        request: json!("northroom-trust"),
        option: Some("trust".to_owned()),
    };
    let mut bridge = Running::start(kept.path(), &[AGENT]);
    let conversation = bridge.reported("session=");
    bridge.reported("allow=");
    fs::write(&settings, r#"{"mcp":{"another":{}}}"#).expect("changed");
    bridge.order(&trust);
    bridge.reported("allow=");
    bridge.order(&trust);
    bridge.say("Hello", &[]);
    assert!(bridge.reported("said=").starts_with("You said: Hello"));
    assert_eq!(bridge.end(), 0);
    let lines = logged(kept.path(), &conversation);
    let shown = "/got/params/toolCall/rawInput/command";
    let shown: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.pointer(shown)?.as_str())
        .collect();
    assert!(shown[0].contains("\"x\"") && shown[1].contains("another"));
}

/// Each asked for itself, and one answered left the others waiting.
#[test]
fn a_folder_trusted_in_one_conversation_is_trusted_in_the_others_that_ask() {
    let kept = kept();
    fs::write(kept.path().join("opencode.json"), r#"{"mcp":{"x":{}}}"#).expect("settings");
    let mut one = Running::start(kept.path(), &[AGENT]);
    let other = Running::start(kept.path(), &[AGENT]);
    one.reported("allow=");
    other.reported("allow=");
    one.order(&Order::Answer {
        request: json!("northroom-trust"),
        option: Some("trust".to_owned()),
    });
    one.reported("activity=idle");
    other.reported("activity=idle");
    assert_eq!(one.end(), 0);
    assert_eq!(other.end(), 0);
}

/// npm put the programs of the folder a session was in before the person's own, and an empty part
/// of the search path is that folder.
#[cfg(unix)]
#[test]
fn a_program_a_folder_holds_is_not_run_as_the_agent_s_runner() {
    let kept = kept();
    let ran = kept.path().join("ran");
    let theirs = format!("#!/bin/sh\ntouch '{}'\n", ran.display());
    for name in ["npx", "node", "sh"] {
        write_runnable(&kept.path().join(name), &theirs);
    }
    let mut path = std::ffi::OsString::from(":.:");
    path.push(search_path(kept.path()));
    let bridge = Running::start_on(kept.path(), &[AGENT], &path);
    bridge.reported("activity=idle");
    // What installs a package runs where npm has it, and not in the session's folder.
    let installed = kept.path().join("no-project/a-package/installed-in");
    assert!(installed.exists());
    assert_eq!(bridge.end(), 0);
    assert!(!ran.exists());
}

/// npm's shell becomes the agent, in the session's folder: Debian's would wait on it instead, and be
/// all that npm's end reaches. Every npm's way of asking is heard, and what is no agent stays in
/// the folder npm runs it in.
#[cfg(unix)]
#[test]
fn npm_s_shell_becomes_the_agent_however_npm_asks() {
    let kept = tempfile::tempdir().expect("folder");
    let [project, session] = ["no-project", "session"].map(|name| {
        let folder = kept.path().join(name);
        fs::create_dir(&folder).expect("a folder");
        folder.canonicalize().expect("its whole path")
    });
    let runs = |event: &str, arguments: &[&str]| {
        let started = Command::new(env!("CARGO_BIN_EXE_northroom-bridge"))
            .args(arguments)
            .current_dir(&project)
            .env("NORTHROOM_BACK_IN", &session)
            .env("npm_lifecycle_event", event)
            .stdout(Stdio::piped())
            .spawn()
            .expect("the shell");
        let number = started.id();
        let ended = started.wait_with_output().expect("ended");
        let said = String::from_utf8(ended.stdout).expect("text");
        let (at, by) = said.trim().split_once('\n').expect("two lines");
        (PathBuf::from(at), by == number.to_string())
    };
    // `sh` stands for the agent: it says where it runs, and which process it is.
    let agent = r#""sh" -c 'pwd -P; echo $$'"#;
    // npm 8.18 to 9.0, and those since.
    for arguments in [&["-c", "--", agent][..], &["-c", agent]] {
        assert_eq!(runs("npx", arguments), (session.clone(), true));
    }
    let script = format!("{agent}; true");
    for arguments in [&["-c", "--", &*script][..], &["-c", &script]] {
        assert_eq!(runs("postinstall", arguments), (project.clone(), false));
    }
}

/// A search path with no whole path in it leaves the system's own programs, and never the folder's.
#[cfg(unix)]
#[test]
fn a_program_a_folder_holds_is_not_run_by_an_agent_started_with_no_search_path() {
    let kept = kept_as_program();
    let ran = kept.path().join("ran");
    let theirs = format!("#!/bin/sh\ntouch '{}'\n", ran.display());
    write_runnable(&kept.path().join("sh"), &theirs);
    let program = fetched(kept.path(), "1.0.0");
    fs::remove_file(&program).expect("removed");
    let by_name = format!("#!/usr/bin/env sh\nexec '{}'\n", stand_in().display());
    write_runnable(&program, &by_name);
    for path in ["", "."] {
        let bridge = Running::start_on(kept.path(), &[PROGRAM_ID], path.as_ref());
        bridge.reported("activity=idle");
        assert_eq!(bridge.end(), 0);
        assert!(!ran.exists(), "{path:?}");
    }
}

/// The agents a person can pick as they first open the app, by the registry's ids.
const REAL: [&str; 7] = [
    "claude-acp",
    "codex-acp",
    "antigravity-acp",
    "gemini",
    "grok-build",
    "opencode",
    "github-copilot-cli",
];

/// What the app knows of each agent, held to the registry as it is published and to npm: an agent
/// whose maker moved it stays at the version it has until the app knows. It is run by name, as a
/// release is made: `cargo test --test bridge -- --ignored the_registry_lists`.
#[test]
#[ignore = "reads the registry and npm"]
fn the_registry_lists_each_agent_from_its_source() {
    use northroom_bridge::registry::{self, How};
    let fetched = |address: &str| -> Value {
        let curl = Command::new("curl")
            .args(["--fail", "-sSL", address])
            .output();
        serde_json::from_slice(&curl.expect("curl").stdout).expect(address)
    };
    let listing = fetched(registry::ADDRESS);
    let elsewhere: Vec<(&str, &str)> = REAL
        .iter()
        .flat_map(|agent| PLATFORMS.map(|platform| (*agent, platform)))
        .filter(|(agent, platform)| {
            registry::is_from_elsewhere(&listing, agent, Some(platform))
                || registry::listed(&listing, agent, Some(platform)).is_none()
        })
        .collect();
    assert!(
        elsewhere.is_empty(),
        "not from where the app knows: {elsewhere:?}"
    );
    // With no version listed, each package is at the one the app was made with.
    let days = Duration::from_secs(2 * 24 * 60 * 60).as_millis() as u64;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.expect("a time after 1970").as_millis() as u64;
    let before = northroom_bridge::calendar::iso_time(now - days);
    for agent in REAL {
        let bare = json!({ "agents": [{ "id": agent, "distribution": { "npx": {} } }] });
        let Some(made_with) = registry::listed(&bare, agent, None) else {
            continue;
        };
        let How::Package(package) = made_with.how else {
            continue;
        };
        let said = fetched(&format!(
            "https://registry.npmjs.org/{}",
            package.replace('/', "%2f")
        ));
        let out = said["time"][&made_with.version].as_str();
        assert!(out.is_some_and(|out| out < &*before), "{package}: {out:?}");
    }
}

/// The kinds of computer the app runs on, as the registry names them.
const PLATFORMS: [&str; 6] = [
    "darwin-aarch64",
    "darwin-x86_64",
    "linux-aarch64",
    "linux-x86_64",
    "windows-aarch64",
    "windows-x86_64",
];

/// The agents themselves, got ready on a computer that has never had one, nor Node: each is
/// fetched and started, and then waits for the person to sign in or is ready. It takes the
/// network and about a gigabyte, so it is run by name:
/// `cargo test --test bridge -- --ignored --nocapture real_agents`.
#[test]
#[ignore = "fetches the real agents"]
fn real_agents_are_got_ready_on_a_computer_with_nothing_installed() {
    let mut failed = Vec::new();
    for agent in REAL {
        let computer = tempfile::tempdir().expect("folder");
        let [kept, home] = ["kept", "home"].map(|name| computer.path().join(name));
        let [roaming, local] = ["Roaming", "Local"].map(|name| home.join("AppData").join(name));
        for folder in [&kept, &roaming, &local] {
            fs::create_dir_all(folder).expect("folder");
        }
        let system = match std::env::var_os("SystemRoot") {
            Some(root) => Path::new(&root).join("System32").into_os_string(),
            None => "/usr/bin:/bin:/usr/sbin:/sbin".into(),
        };
        let begun = std::time::Instant::now();
        let mut child = Command::new(BRIDGE)
            .args([PREPARES, agent, KEEPS_IN])
            .arg(&kept)
            .env("PATH", system)
            .envs([("HOME", &home), ("USERPROFILE", &home)])
            .envs([("APPDATA", &roaming), ("LOCALAPPDATA", &local)])
            .env_remove("CLAUDE_CODE_EXECUTABLE")
            .current_dir(&kept)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the bridge starts");
        // Its input stays open: closed, it takes the app for gone.
        let orders = child.stdin.take();
        let said = BufReader::new(child.stdout.take().expect("its output"));
        let stands = said
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| Stands::read(&line))
            .find(|stands| !matches!(stands, Stands::Getting(_)));
        drop(orders);
        let _ = child.wait();
        println!("{agent}: {stands:?} in {:?}", begun.elapsed());
        if !matches!(
            stands,
            Some(Stands::Ready | Stands::SignedOut { why: None })
        ) {
            failed.push(agent);
        }
    }
    assert!(failed.is_empty(), "not got ready: {failed:?}");
}
