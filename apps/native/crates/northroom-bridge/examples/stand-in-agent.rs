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
//! folder's `nr-receipt`, which the check puts there, or a film, `before.mp4` or `after.mp4`,
//! where the check recorded one; and it ends its turn there, as an agent ends one with its
//! receipt.
//! `steer` has it take a step a second for eight seconds; what is said meanwhile it takes into
//! that turn at its next step (`_session/steering`, as Claude's and Codex's adapters do), says
//! so, and ends the turn a step later.
//! What an app that says it shows them gets, as Claude's adapter sends it (and something else
//! to an app that does not): `plan` has it write a plan out (`plan_update` as Markdown), `notice`
//! has it tell of an MCP server that failed to start, and `compact` has it say its context is
//! 92% full and compact it, keeping a summary. Its fast mode is an option turned on and off.
//! `look` has it look at each picture sent with it, a step that gives the picture back as
//! Claude's adapter gives one, and at one that is gone, a step that fails. `alone` has it end
//! its turn and go on by itself two seconds later, a step a second for `ALONE_STEPS` seconds,
//! as Claude does when something it left running ends; a stop ends that.
//! `limit` has its turn end on its plan's rate limit, as Claude's adapter ends one, after it
//! tells that a five-hour limit is used up until two hours on; `quota` has it tell that a
//! week's limit is 81% used (`quota/status_update`, as Claude's and Codex's adapters tell it).
//! It has a mode, as an agent's adapter has: Manual, Plan or Auto.
//! `mermaid` has it say a flowchart and a sequence diagram in Mermaid, the flowchart written a
//! piece every half second as an agent writes one, then a diagram that cannot be drawn.
//! Opened with folders besides the session's (`additionalDirectories`), it says which after
//! each thing it says back.
//! Started with `STAND_IN_SIGNS_IN` set, it opens no conversation until it is signed in to, the
//! one way it has. Set to `several` it has two ways, as Codex's adapter has, of which the API
//! key's is refused, and to an app that shows a page a third, a page and a code to type there:
//! it is signed in to that way `SIGNS_IN_AFTER` after it is told the person went to the page. Set
//! to `signed-in` it has them and is signed in already. It tells of
//! the account it is signed in to with (`auth/status_update`) and signs out of it when asked
//! (`logout`), after which it takes nothing said until it is signed in to again.
//! Its only way is Grok's too: asked for with `_meta.headless`, it says where to sign in on its
//! errors, and is signed in to `SIGNS_IN_AFTER` later.
//! Set to `program` it signs in as Claude's adapter does: its two ways are its own program to
//! run (the protocol's `terminal` way), which it lists only to an app that says it runs one.
//! It opens a conversation signed out and takes nothing said in it; run with `--cli auth login
//! --claudeai` it signs the person in, which a file in the folder it runs in records
//! (`.stand-in-signed-in`), and with `--console` it fails. A conversation opened before the
//! sign-in stays signed out, as Claude's does for a while: only one opened after it is signed
//! in. With `STAND_IN_SIGN_IN_WAITS` set, the sign-in waits until it is ended, as one waits on
//! a browser, with its process's number in `.stand-in-signing-in`. With `STAND_IN_SIGN_IN_ASKS`
//! set it says where to sign in and asks for the code shown there, and takes `CODE` alone. Set to
//! `program-first` it is the same, but opens no conversation until it is started signed in, as
//! Copilot's does. Run with `--cli auth status` it
//! says whether the person is signed in, as Claude's does.
//! Told where Codex's program is (`CODEX_PATH`), it runs it as Codex's adapter does, asks it one
//! thing, and lists the answers it has had from it in `codex-answered`, in the folder it runs in.
//! To an app that takes them it names the place before each thing said after the first
//! (`cursor_update`), and goes back to one when asked (`session/rewind`, as Claude's adapter
//! does): it forgets what was said from there on, which `recall` has it say back. It does not
//! go back to before something said with `pinned` in it.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// What the stand-in is in the middle of.
#[derive(Default)]
struct Agent {
    model: String,
    effort: String,
    mode: String,
    fast: bool,
    /// What the app said it shows, of what an agent sends only to an app that does.
    shows: Shows,
    /// The prompt it waits to end: its id, and what it waits for.
    waits: Option<(Value, Waits)>,
    /// It opens no conversation: the person is to sign in first.
    signed_out: bool,
    /// The conversations it opened signed out, when it signs in by its program: it takes
    /// nothing said in them.
    signed_out_in: Vec<String>,
    ways: Ways,
    /// The sign-in it sent the person to a page for, until it is told whether they went.
    signs_in: Option<Value>,
    /// How many conversations it has opened anew: each is named by its number.
    opened: u64,
    /// The folders the conversation open now works in besides the session's.
    folders: Vec<String>,
    /// What the person said in each turn of the conversation open now, which it goes back in.
    remembers: Vec<String>,
    /// The turn `steer` began, which runs on its own thread.
    long: Arc<Mutex<Long>>,
    /// What it does by itself after `alone` is to stop.
    stopped: Arc<AtomicBool>,
}

/// The turn `steer` began, as its thread and what it is told share it.
#[derive(Default)]
struct Long {
    /// The prompt it answers, while it runs.
    prompt: Option<Value>,
    /// What was said into it that it has not taken yet.
    steered: Vec<String>,
    /// It was told to stop.
    stopped: bool,
}

/// What the app said it shows (`clientCapabilities`), of what an agent sends only to an app that
/// does.
#[derive(Clone, Copy, Default)]
struct Shows {
    plans: bool,
    notices: bool,
    compactions: bool,
    switches: bool,
    /// The places a conversation can go back to, and going back to one.
    places: bool,
    goes_back: bool,
}

impl Shows {
    /// What the app says it shows in what it asked first, `params`.
    fn of(params: &Value) -> Self {
        let can = &params["clientCapabilities"];
        let has = |at: &str| can.pointer(at).is_some_and(Value::is_object);
        Self {
            plans: has("/plan"),
            notices: has("/session/notices"),
            compactions: has("/session/compaction"),
            switches: has("/session/configOptions/boolean"),
            places: has("/session/cursors"),
            goes_back: has("/session/rewind"),
        }
    }
}

/// How many steps `steer`'s turn takes when nothing is said into it.
const LONG_STEPS: usize = 8;

/// How many steps it takes by itself after `alone`.
const ALONE_STEPS: usize = 8;

/// The variable that has the stand-in want a sign-in first, and what it is set to for the
/// stand-in to have two ways of signing in, and to have them signed in already.
const SIGNS_IN: &str = "STAND_IN_SIGNS_IN";
const SEVERAL: &str = "several";
const SIGNED_IN: &str = "signed-in";
const BY_PROGRAM: &str = "program";
const BY_PROGRAM_FIRST: &str = "program-first";
/// The first of the arguments the stand-in signs in by when run with them, the last of those
/// its way that fails has, the file that records it signed in, in the folder it runs in, and
/// the variable that has a sign-in wait until it is ended.
const SIGNS_IN_BY: &str = "--cli";
const FAILS_BY: &str = "--console";
const SIGNED_IN_FILE: &str = ".stand-in-signed-in";
const SIGNING_IN_FILE: &str = ".stand-in-signing-in";
const SIGN_IN_WAITS: &str = "STAND_IN_SIGN_IN_WAITS";
const SIGN_IN_ASKS: &str = "STAND_IN_SIGN_IN_ASKS";
const CODE: &str = "the-code";
/// The way of signing in the stand-in has alone, and of its several, those it takes: the second
/// by a page and a code.
const ONLY_WAY: &str = "stand-in.example";
const TAKEN_WAY: &str = "chat-gpt";
const CODE_WAY: &str = "chat-gpt-device-code";
/// The number of its request that sends the person to the page, and how long they take there.
const SENDS_TO_PAGE: u64 = 903;
const SIGNS_IN_AFTER: std::time::Duration = std::time::Duration::from_secs(1);

/// The ways of signing in the stand-in has.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Ways {
    #[default]
    None,
    One,
    /// Several, as Codex's adapter has: its ChatGPT sign-in, an API key, and the first by a page
    /// and a code, listed only to an app that shows a page.
    Several,
    /// Two that are its own program to run, as Claude's adapter has, listed only to an app
    /// that runs one.
    Program,
}

impl Ways {
    /// What the variable `set` to this asks for: the ways, and whether the stand-in starts
    /// signed out.
    fn asked(set: Option<&str>) -> (Self, bool) {
        match set {
            None => (Self::None, false),
            Some(SIGNED_IN) => (Self::Several, false),
            // It opens conversations signed out: only what is said in one is refused.
            Some(BY_PROGRAM) => (Self::Program, false),
            Some(BY_PROGRAM_FIRST) => (Self::Program, !is_signed_in_to()),
            Some(SEVERAL) => (Self::Several, true),
            Some(_) => (Self::One, true),
        }
    }

    /// The ways as the agent lists them to an app that `runs` a program to sign in, or
    /// does not, and that `shows` a page, or does not.
    fn listed(self, runs: bool, shows: bool) -> Value {
        match self {
            Self::None => json!([]),
            Self::Program if !runs => json!([]),
            Self::Program => json!([
                { "id": "claude-ai-login", "name": "Claude Subscription",
                  "description": "Use Claude subscription ", "type": "terminal",
                  "args": [SIGNS_IN_BY, "auth", "login", "--claudeai"] },
                { "id": "console-login", "name": "Anthropic Console",
                  "description": "Use Anthropic Console (API usage billing)",
                  "type": "terminal",
                  "args": [SIGNS_IN_BY, "auth", "login", FAILS_BY],
                  "env": { "STAND_IN_WAY": "console" } },
            ]),
            Self::One => json!([{ "id": ONLY_WAY, "name": "Stand-in",
                "description": "Sign in with Stand-in" }]),
            Self::Several => {
                let mut ways = vec![
                    json!({ "id": TAKEN_WAY, "name": "ChatGPT",
                        "description": "Use ChatGPT to authenticate" }),
                    json!({ "id": "api-key", "name": "API Key",
                        "description": "Use an API key to authenticate" }),
                ];
                if shows {
                    ways.push(json!({ "id": CODE_WAY, "name": "ChatGPT (device code)",
                        "description": "Sign in to ChatGPT by opening a verification page and \
                            entering a one-time code" }));
                }
                Value::Array(ways)
            }
        }
    }
}
/// What the id of the place before a turn begins with, the turn's number after it.
const BEFORE_TURN: &str = "before:turn-";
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

/// Signs in as the stand-in's own program run for it does, by the `arguments` after the
/// first: the status it ends with. It says what Claude's says, a line at a time.
fn sign_in_by_program(arguments: &[String]) -> i32 {
    println!("Opening browser to sign in…");
    if std::env::var_os(SIGN_IN_ASKS).is_some() {
        // Who signs in may be at another computer, and is told where to.
        let from_afar = std::env::var_os("SSH_CONNECTION").is_some();
        println!("If the browser didn't open, visit:");
        println!("https://stand-in.example/authorize?code=true&from_afar={from_afar}");
        print!("Paste code here if prompted > ");
        let _ = std::io::stdout().flush();
        let mut typed = String::new();
        let _ = std::io::stdin().read_line(&mut typed);
        if typed.trim() != CODE {
            eprintln!("Login failed: the stand-in does not know that code");
            return 1;
        }
    }
    if std::env::var_os(SIGN_IN_WAITS).is_some() {
        // A check finds the one waiting by its number.
        let _ = std::fs::write(SIGNING_IN_FILE, std::process::id().to_string());
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    if arguments.last().map(String::as_str) == Some(FAILS_BY) {
        eprintln!("Login failed: the stand-in takes no Console account");
        return 1;
    }
    match std::fs::write(SIGNED_IN_FILE, "") {
        Ok(()) => {
            println!("Login successful.");
            0
        }
        Err(error) => {
            eprintln!("Login failed: {error}");
            1
        }
    }
}

/// Whether the stand-in's own program signed the person in.
fn is_signed_in_to() -> bool {
    std::path::Path::new(SIGNED_IN_FILE).exists()
}

/// Says whether the person is signed in, as Claude's program does, and the status it ends with.
fn says_account() -> i32 {
    let by_program = std::env::var(SIGNS_IN).is_ok_and(|set| set == BY_PROGRAM);
    let signed_in = !by_program || is_signed_in_to();
    println!("{}", json!({ "loggedIn": signed_in }));
    i32::from(!signed_in)
}

fn main() {
    // What it is listed to be started with comes first, as it does for the agents it goes by.
    let listed = |argument: &String| matches!(argument.as_str(), "--acp" | "acp");
    let arguments = std::env::args().skip(1).skip_while(listed);
    let arguments: Vec<String> = arguments.collect();
    if arguments == [SIGNS_IN_BY, "auth", "status"] {
        std::process::exit(says_account());
    }
    if arguments.first().map(String::as_str) == Some(SIGNS_IN_BY) {
        std::process::exit(sign_in_by_program(&arguments));
    }
    let set = std::env::var(SIGNS_IN).ok();
    let (ways, signed_out) = Ways::asked(set.as_deref());
    let mut agent = Agent {
        model: "smart".to_owned(),
        effort: "medium".to_owned(),
        mode: "default".to_owned(),
        fast: false,
        shows: Shows::default(),
        waits: None,
        signed_out,
        signed_out_in: Vec::new(),
        ways,
        signs_in: None,
        opened: 0,
        folders: Vec::new(),
        remembers: Vec::new(),
        long: Arc::default(),
        stopped: Arc::default(),
    };
    let codex = std::env::var_os("CODEX_PATH").and_then(runs_codex);
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        agent.hear(&message);
    }
    drop(codex);
}

/// Runs the Codex at `program` and asks it one thing, then lists each answer it gives in a file of
/// the folder it runs in. It goes as what is returned does.
fn runs_codex(program: std::ffi::OsString) -> Option<std::process::ChildStdin> {
    use std::process::{Command, Stdio};
    let mut codex = Command::new(program);
    codex.arg("app-server").stdin(Stdio::piped());
    let mut codex = codex.stdout(Stdio::piped()).spawn().ok()?;
    let (mut asks, answers) = (codex.stdin.take()?, codex.stdout.take()?);
    writeln!(asks, "{}", json!({ "id": 1, "method": "initialize" })).ok()?;
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(answers)
            .lines()
            .map_while(Result::ok)
        {
            let answer: Value = serde_json::from_str(&line).unwrap_or_default();
            if answer.get("id").is_some() {
                let mut kept = std::fs::OpenOptions::new();
                let kept = kept.create(true).append(true).open("codex-answered");
                let _ = kept.and_then(|mut kept| writeln!(kept, "{answer}"));
            }
        }
    });
    Some(asks)
}

fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

fn answer(id: &Value, result: Value) {
    say(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
}

/// The session of the conversation open now, which all it says there names.
static OPEN: Mutex<String> = Mutex::new(String::new());

fn open_now() -> String {
    lock(&OPEN).clone()
}

fn update(update: Value) {
    update_in(&open_now(), update);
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
        true => (open_now(), agent(n)),
        false => (agent(n), open_now()),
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

/// `steer`'s turn on its thread: `LONG_STEPS` steps, or one more after it took what was said
/// into it, and then its end.
fn run_steps(long: &Mutex<Long>) {
    let mut ends_at = LONG_STEPS;
    let mut step = 1;
    while step <= ends_at {
        std::thread::sleep(std::time::Duration::from_secs(1));
        match take_step(long, step) {
            None => return,
            Some(true) => ends_at = step + 1,
            Some(false) => {}
        }
        step += 1;
    }
    words("Done reading.");
    if let Some(id) = lock(long).prompt.take() {
        answer(&id, json!({ "stopReason": "end_turn" }));
    }
}

/// Step `step` of `steer`'s turn, which takes what was said into the turn since the last: whether
/// it took any. `None` once the turn was stopped.
fn take_step(long: &Mutex<Long>, step: usize) -> Option<bool> {
    let mut long = lock(long);
    if long.stopped || long.prompt.is_none() {
        return None;
    }
    update(json!({ "sessionUpdate": "tool_call",
        "toolCallId": format!("s{step}"), "title": format!("Read part {step}"),
        "kind": "read", "status": "completed" }));
    let steered = std::mem::take(&mut long.steered);
    if steered.is_empty() {
        return Some(false);
    }
    words(&format!("Taken at step {step}: {}.", steered.join(" ")));
    Some(true)
}

/// What `shared` holds, whatever a thread that held it did.
fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The list `params` holds at `name`, or none.
fn list(params: &Value, name: &str) -> Vec<Value> {
    params[name].as_array().cloned().unwrap_or_default()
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
            Some("initialize") => {
                self.shows = Shows::of(params);
                let runs = params.pointer("/clientCapabilities/auth/terminal");
                let shows = params.pointer("/clientCapabilities/elicitation/url");
                let ways = self
                    .ways
                    .listed(runs == Some(&json!(true)), shows.is_some());
                answer(&id, hello(ways));
            }
            Some("authenticate") => self.sign_in(&id, params),
            Some("logout") => {
                self.signed_out = true;
                answer(&id, json!({}));
                account(false);
            }
            Some("session/new" | "session/prompt") if self.signed_out => {
                refuse(&id, -32000, "Authentication required");
            }
            Some("session/prompt") if self.opened_signed_out(params) => {
                refuse(&id, -32000, "Authentication required");
            }
            Some("session/new") => {
                self.folders = folders(params);
                self.remembers.clear();
                self.opened += 1;
                let session = format!("stand-in-{}", self.opened);
                lock(&OPEN).clone_from(&session);
                // Signed in by its program or not, as the conversation opens, and for as
                // long as it is open.
                let signed_in = self.ways != Ways::Program || is_signed_in_to();
                if !signed_in {
                    self.signed_out_in.push(session.clone());
                }
                answer(
                    &id,
                    json!({ "sessionId": session, "configOptions": self.options() }),
                );
                update(commands());
                account(signed_in);
            }
            Some("session/list") => answer(&id, earlier()),
            Some("session/close") => answer(&id, json!({})),
            Some("session/load") => {
                self.folders = folders(params);
                let session = params["sessionId"].as_str().unwrap_or_default();
                session.clone_into(&mut lock(&OPEN));
                update(json!({ "sessionUpdate": "user_message_chunk",
                    "content": { "type": "text", "text": "What was said before?" } }));
                words("Said before.");
                answer(&id, json!({ "configOptions": self.options() }));
                update(commands());
            }
            Some("session/prompt") => self.prompted(id, params),
            Some("session/rewind") => self.go_back(&id, params),
            Some("_session/steering") => self.steered(&id, params),
            Some("session/set_config_option") => self.set(&id, params),
            // An agent it started is stopped on its own; the conversation's stop ends its turn.
            Some("session/cancel") => match params["sessionId"].as_str() {
                Some(session) if session.starts_with("stand-in-agent-") => {
                    let n = session.trim_start_matches("stand-in-agent-");
                    agent_stands(n.parse().unwrap_or(0), "idle", Some("cancelled"));
                }
                _ => {
                    self.stop_steps();
                    self.stopped.store(true, Ordering::Relaxed);
                    self.end("cancelled");
                }
            },
            None => self.answered(message),
            Some(_) => say(&json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": "Method not found" } })),
        }
    }

    /// Whether what `params` say is said in a conversation that was opened signed out.
    fn opened_signed_out(&self, params: &Value) -> bool {
        let session = params["sessionId"].as_str();
        session.is_some_and(|session| self.signed_out_in.iter().any(|out| out == session))
    }

    /// Signs in by the way `params` names, when it is one the stand-in takes.
    fn sign_in(&mut self, id: &Value, params: &Value) {
        let way = params["methodId"].as_str();
        if way == Some(CODE_WAY) {
            self.signs_in = Some(id.clone());
            return say(
                &json!({ "jsonrpc": "2.0", "id": SENDS_TO_PAGE, "method": "elicitation/create",
                "params": { "mode": "url", "requestId": id, "elicitationId": "stand-in-page",
                    "url": "https://stand-in.example/device",
                    "message": "Sign in to ChatGPT and enter this code: AB12-CD345" } }),
            );
        }
        if !matches!(way, Some(ONLY_WAY | TAKEN_WAY)) {
            return refuse(id, -32000, "Sign-in did not complete");
        }
        if way == Some(ONLY_WAY) && params["_meta"]["headless"] == true {
            eprintln!("To sign in, open this URL in your browser:");
            eprintln!("  https://stand-in.example/device?user_code=AB12-CD345");
            std::thread::sleep(SIGNS_IN_AFTER);
        }
        self.signed_in(id);
    }

    /// The person signed in, as the request `id` asked.
    fn signed_in(&mut self, id: &Value) {
        self.signed_out = false;
        answer(id, json!({}));
        account(true);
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
            self.fast_option(),
            { "id": "mode", "name": "Mode", "category": "mode", "type": "select",
              "currentValue": self.mode, "options": [
                { "value": "default", "name": "Manual" },
                { "value": "plan", "name": "Plan" },
                { "value": "auto", "name": "Auto" },
              ] },
        ])
    }

    /// Its fast mode, as Claude's adapter offers it: on or off to an app that takes switches,
    /// else as a choice of two.
    fn fast_option(&self) -> Value {
        let named = json!({ "id": "fast", "name": "Fast mode", "category": "speed",
            "description": "Faster responses" });
        let mut option = named;
        if self.shows.switches {
            option["type"] = json!("boolean");
            option["currentValue"] = json!(self.fast);
        } else {
            option["type"] = json!("select");
            option["currentValue"] = json!(if self.fast { "on" } else { "off" });
            option["options"] =
                json!([{ "value": "off", "name": "Off" }, { "value": "on", "name": "On" }]);
        }
        option
    }

    fn set(&mut self, id: &Value, params: &Value) {
        let value = params["value"].as_str().unwrap_or("").to_owned();
        match params["configId"].as_str() {
            // A model it does not list is refused, as an agent refuses one it has not.
            Some("model") if !["fast", "smart"].contains(&value.as_str()) => {
                return say(&json!({ "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32602, "message": "No such model." } }));
            }
            Some("model") => self.model = value,
            Some("effort") => self.effort = value,
            Some("mode") => self.mode = value,
            Some("fast") => self.fast = params["value"] == json!(true) || value == "on",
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
        self.place(&text);
        said_first(&text, self.shows);
        looks_at(&text, &blocks);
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
                "params": { "sessionId": open_now(),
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
        } else if text.contains("limit") {
            // As Claude's adapter ends a turn its plan's limit stopped (`exceededError`).
            say(
                &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32003,
                "message": "You've hit your limit · resets 5pm (America/Los_Angeles)",
                "data": { "errorKind": "rate_limit" } } }),
            );
        } else if text.contains("steer") {
            self.take_steps(id);
        } else if text.contains("agents") {
            start_agents();
            answer(&id, json!({ "stopReason": "end_turn" }));
        } else if text.contains("alone") {
            words("The build is running. I'll go on when it ends.");
            costs();
            answer(&id, json!({ "stopReason": "end_turn" }));
            self.goes_on();
        } else if text.contains("slow") {
            words("Thinking it over");
            self.waits = Some((id, Waits::Stop));
        } else if asks_receipt(&text) {
            // A receipt is the last an agent says in its turn (the `receipt` skill).
            answer(&id, json!({ "stopReason": "end_turn" }));
        } else if text.contains("recall") {
            self.recall();
            answer(&id, json!({ "stopReason": "end_turn" }));
        } else {
            self.say_back(&text, pictures, links);
            answer(&id, json!({ "stopReason": "end_turn" }));
        }
    }

    /// Goes on by itself, outside any turn, until it is done or stopped, and says that piece
    /// of work is over as Claude's adapter does: what it cost.
    fn goes_on(&self) {
        let stopped = self.stopped.clone();
        stopped.store(false, Ordering::Relaxed);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            for step in 1..=ALONE_STEPS {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                update(json!({ "sessionUpdate": "tool_call",
                    "toolCallId": format!("o{step}"), "title": format!("Check part {step}"),
                    "kind": "read", "status": "completed" }));
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            if !stopped.load(Ordering::Relaxed) {
                words("The build passed.");
            }
            costs();
        });
    }

    /// Says what the person said before this turn, of what it remembers.
    fn recall(&self) {
        let before = &self.remembers[..self.remembers.len().saturating_sub(1)];
        words(&match before {
            [] => "You said nothing before this.".to_owned(),
            before => format!("Before this you said: {}.", before.join("; ")),
        });
    }

    /// Answers `text` as it answers anything: a step, then the words said back with how many
    /// `pictures` and `links` came with them, what it is set to and the folders it works in.
    fn say_back(&self, text: &str, pictures: usize, links: usize) {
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
        if !self.folders.is_empty() {
            words(&format!(" I also work in {}.", self.folders.join(" and ")));
        }
    }

    /// Remembers that the person said `text` in a turn, and names the place before it for an
    /// app that takes places, as Claude's adapter does: none before the first thing said,
    /// which has nothing before it to go back to, nor before a command.
    fn place(&mut self, text: &str) {
        self.remembers.push(text.to_owned());
        let turn = self.remembers.len();
        if !self.shows.places || turn < 2 || text.trim_start().starts_with('/') {
            return;
        }
        let mut can = json!({ "fork": {} });
        if self.shows.goes_back {
            can["rewind"] = json!({});
        }
        update(json!({ "sessionUpdate": "cursor_update",
            "cursorId": format!("{BEFORE_TURN}{turn}"), "capabilities": can,
            "anchor": { "type": "user_message", "messageId": format!("said-{turn}"),
                "position": "before" } }));
    }

    /// Goes back to the place `params` names: what was said from that turn on is forgotten.
    /// Refused as Claude's adapter refuses, for a place it did not name, and for one before
    /// something said with "pinned" in it.
    fn go_back(&mut self, id: &Value, params: &Value) {
        let place = params["cursorId"].as_str().unwrap_or("");
        let turn = place.strip_prefix(BEFORE_TURN);
        let turn = turn.and_then(|turn| turn.parse::<usize>().ok());
        let Some(turn) = turn.filter(|turn| (2..=self.remembers.len()).contains(turn)) else {
            return refuse(
                id,
                -32602,
                &format!("Cursor {place} is not a rewind position"),
            );
        };
        if self.waits.is_some() || self.remembers[turn - 1].contains("pinned") {
            let why = "The conversation was not rewound: the stand-in could not resume at \
                the cursor. Try again.";
            return refuse(id, -32603, why);
        }
        self.remembers.truncate(turn - 1);
        update(json!({ "sessionUpdate": "session_rewound", "cursorId": place }));
        answer(id, json!({}));
    }

    /// The bridge answered the request for leave, or the questions.
    fn answered(&mut self, message: &Value) {
        if message["id"] == AGENT_ASKS {
            return agent_answered(message);
        }
        if let Some(id) = self.signs_in.take_if(|_| message["id"] == SENDS_TO_PAGE) {
            if message["result"]["action"] != "accept" {
                return refuse(&id, -32000, "Sign-in did not complete");
            }
            std::thread::sleep(SIGNS_IN_AFTER);
            return self.signed_in(&id);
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

    /// Begins `steer`'s turn: a step a second, on a thread of its own.
    fn take_steps(&mut self, id: Value) {
        *lock(&self.long) = Long {
            prompt: Some(id),
            ..Long::default()
        };
        let long = Arc::clone(&self.long);
        std::thread::spawn(move || run_steps(&long));
    }

    /// Stops `steer`'s turn, when it runs: it ends as stopped.
    fn stop_steps(&mut self) {
        let mut long = lock(&self.long);
        long.stopped = true;
        if let Some(id) = long.prompt.take() {
            answer(&id, json!({ "stopReason": "cancelled" }));
        }
    }

    /// What the person said into the turn in flight: `steer`'s turn takes it at its next step,
    /// and with no turn in flight it is left to the bridge, as the bridge asks.
    fn steered(&mut self, id: &Value, params: &Value) {
        let text: String = list(params, "prompt")
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect();
        let mut long = lock(&self.long);
        if long.prompt.is_some() {
            long.steered.push(text);
            answer(id, json!({ "outcome": "injected" }));
        } else {
            answer(
                id,
                json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }),
            );
        }
    }

    fn end(&mut self, reason: &str) {
        if let Some((id, _)) = self.waits.take() {
            answer(&id, json!({ "stopReason": reason }));
        }
    }
}

/// How the limits of the plan stand, when what was `said` asks for them: one nearly used up
/// for "quota", and one used up besides for "limit".
fn said_limits(said: &str) {
    if said.contains("quota") {
        limits(json!([WEEK.meter(81.4, "warning")]));
    }
    if said.contains("limit") {
        limits(json!([
            FIVE_HOURS.meter(100.0, "exceeded"),
            WEEK.meter(81.4, "warning")
        ]));
    }
}

/// What some words in what was `said` have the stand-in do before it answers.
fn said_first(said: &str, shows: Shows) {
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
        // To an app that shows plans, as a plan of its own, as Claude's adapter sends its list.
        let list = |first: &str, second: &str| {
            let entries = json!([
                { "content": "Pick the paint", "priority": "high", "status": first },
                { "content": "Paint the wall", "priority": "medium", "status": second },
            ]);
            match shows.plans {
                true => json!({ "sessionUpdate": "plan_update",
                    "plan": { "type": "items", "planId": "plan", "entries": entries } }),
                false => json!({ "sessionUpdate": "plan", "entries": entries }),
            }
        };
        update(list("in_progress", "pending"));
        update(list("completed", "in_progress"));
    }
    if said.contains("full") {
        update(json!({ "sessionUpdate": "usage_update", "used": 850_000, "size": 1_000_000 }));
    }
    said_limits(said);
    told_first(said, shows);
    said_at_length_first(said);
}

/// A limit of the plan the stand-in tells of: what it is called, the window it is over as the
/// protocol writes one, and how long from now it starts over.
struct Meter {
    label: &'static str,
    window: &'static str,
    starts_over_in_seconds: u64,
}

const FIVE_HOURS: Meter = Meter {
    label: "5-hour limit",
    window: "PT5H",
    starts_over_in_seconds: 2 * 3600,
};
const WEEK: Meter = Meter {
    label: "Weekly limit",
    window: "P7D",
    starts_over_in_seconds: 2 * 86_400,
};

impl Meter {
    /// The meter as an agent tells of it, `used` of a hundred and standing as `status` says.
    fn meter(&self, used: f64, status: &str) -> Value {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let at = now.map_or(0, |now| now.as_secs()) + self.starts_over_in_seconds;
        // On the hour, as a plan's limits start over.
        let at = at - at % 3600;
        json!({ "label": self.label, "meterId": self.window, "window": self.window,
            "resetsAt": written(at), "status": status, "usedPercent": used })
    }
}

/// Tells how the plan's limits stand, as Claude's and Codex's adapters tell it: `meters` in
/// the plan's pool, and a pool with none.
fn limits(meters: Value) {
    say(
        &json!({ "jsonrpc": "2.0", "method": "quota/status_update", "params": { "pools": [
        { "poolId": "plan", "label": "Plan usage", "state": "available", "meters": meters },
        { "poolId": "extra_usage", "label": "Extra usage", "state": "unavailable", "meters": [] },
    ] } }),
    );
}

/// The moment `seconds` after the start of 1970 as the protocol writes one, in universal time
/// (`2026-12-22T22:00:00.000Z`).
fn written(seconds: u64) -> String {
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    // The days since 1970 as a date, counted in years that begin in March.
    let shifted = days + 719_468;
    let (era, of_era) = (shifted / 146_097, shifted % 146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = (shifted_month + 2) % 12 + 1;
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (of_day / 3600, of_day % 3600 / 60, of_day % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z")
}

/// What some words in what was `said` have the stand-in tell first of what an agent sends only
/// to an app that `shows` it, as Claude's adapter sends it: a plan written out (`plan`), a
/// notice (`notice`) and a compaction of its context (`compact`). To an app that does not, as
/// the adapter does then: the notice as its words, the compaction as a step.
fn told_first(said: &str, shows: Shows) {
    if said.contains("plan") && shows.plans {
        update(json!({ "sessionUpdate": "plan_update",
            "plan": { "type": "markdown", "planId": "plan-mode", "content": PLANNED } }));
    }
    if said.contains("notice") {
        let (title, about) = (
            "MCP server \"github\" failed to start",
            "Its tools are unavailable in this session. Run /mcp for the error.",
        );
        match shows.notices {
            true => update(json!({ "sessionUpdate": "notice", "severity": "warning",
                "title": title, "description": about })),
            false => words(&format!("\n> **{title}:** {about}\n\n")),
        }
    }
    if said.contains("compact") {
        update(json!({ "sessionUpdate": "usage_update", "used": 920_000, "size": 1_000_000 }));
        compact(shows.compactions);
    }
}

/// Compacts the stand-in's context, as Claude's adapter tells of it: with the summary kept to an
/// app that shows compactions, else as a step.
fn compact(shown: bool) {
    if !shown {
        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c1",
            "title": "Compact conversation", "kind": "think", "status": "completed" }));
        return;
    }
    let compaction = |status: &str| json!({ "sessionUpdate": "compaction_update", "compactionId": "c1", "status": status });
    update(compaction("in_progress"));
    for summary in [
        "The person is painting the hall. ",
        "Ochre was picked for the north wall; the door stays green.",
    ] {
        update(
            json!({ "sessionUpdate": "compaction_summary_chunk", "compactionId": "c1",
            "content": { "type": "text", "text": summary } }),
        );
    }
    update(compaction("completed"));
}

/// The plan `plan` has the stand-in write out, as Claude's plan mode writes one.
const PLANNED: &str = "# Paint the hall

1. **Prepare** the north wall: fill the cracks and sand them.
2. **Prime** it, one coat, and let it dry overnight.
3. **Paint** two coats of ochre, four hours apart.

The door to the kitchen stays green.";

/// What some words in what was `said` have the stand-in say at length before it answers: a
/// log read and a table (`render`), a file of 300 lines written again with two lines far apart
/// changed, as an agent's Write sends the whole file before and after (`rewrite`), a finished
/// change with its pictures (`receipt`), and an answer longer than a window (`code`).
fn said_at_length_first(said: &str) {
    if said.contains("rewrite") {
        let before: String = (1..=300)
            .map(|line| format!("Line {line} of the plan: keep the wall at its colour.\n"))
            .collect();
        let after = before
            .replace("Line 120 of the plan: keep", "Line 120 of the plan: paint")
            .replace(
                "Line 260 of the plan: keep the wall at its colour.\n",
                "Line 260 of the plan: keep the wall at its colour.\nLine 260½: and the door.\n",
            );
        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t8",
            "title": "Write plan.md", "kind": "edit", "status": "completed",
            "rawInput": { "file_path": "/work/plan.md" },
            "content": [{ "type": "diff", "path": "/work/plan.md",
                "oldText": before, "newText": after }] }));
        words("Changed two lines of plan.md.");
    }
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
    if asks_receipt(said) {
        words(&receipt(&std::env::temp_dir().join("nr-receipt")));
    }
    if said.contains("mermaid") {
        diagrams();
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

/// What `mermaid` has the stand-in say: a flowchart written a piece at a time, as an agent's
/// words come, so its block is seen while its fence is still open; a sequence diagram; and a
/// diagram that cannot be drawn, with why.
fn diagrams() {
    words("Here is how a file reaches the screen.\n\n");
    for piece in FLOWCHART.split_inclusive('\n') {
        words(piece);
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    words(SEQUENCE);
    words(UNDRAWN);
}

/// The flowchart `mermaid` writes a line at a time.
const FLOWCHART: &str = "```mermaid
flowchart LR
  File[File on the drive] --> Core{Core reads it}
  Core -->|a format it knows| Types[Northroom's own types]
  Core -->|anything else| Details[Its details]
  Types --> Shell[Shell draws the marks]
  Details --> Shell
  Shell --> Screen([On screen])
```

";

/// The sequence diagram `mermaid` says whole.
const SEQUENCE: &str = "And how a conversation asks for leave:

```mermaid
sequenceDiagram
  autonumber
  actor You
  participant App
  participant Bridge
  participant Agent
  You->>App: Fix the failing test
  App->>Bridge: session/prompt
  Bridge->>Agent: prompt
  Agent-->>Bridge: request_permission (edit)
  Bridge-->>App: Needs you
  alt allowed
    You->>App: Allow
    App->>Bridge: allow_once
    Bridge->>Agent: outcome
    Agent-->>App: Finished
  else denied
    You->>App: Deny
    Agent-->>App: Stopped
  end
  Note over App,Bridge: The log keeps every message
```

";

/// A diagram `mermaid` says that cannot be drawn.
const UNDRAWN: &str = "This one has a mistake in it:

```mermaid
flowchart TD
  A[Start] --> B{Ready?
  B -->|yes| C[[Go
```
";

/// Says what a piece of its work cost, as Claude's adapter does when one is over, in a turn or
/// outside one.
fn costs() {
    update(
        json!({ "sessionUpdate": "usage_update", "used": 10, "size": 100,
        "cost": { "amount": 0.01, "currency": "USD" } }),
    );
}

/// Looks at each picture among the `blocks` said to it, then at one that is gone, when what was
/// `said` with them has it look.
fn looks_at(said: &str, blocks: &[Value]) {
    if !said.contains("look") {
        return;
    }
    let pictures = blocks.iter().filter(|block| block["type"] == "image");
    for (at, picture) in pictures.enumerate() {
        update(
            json!({ "sessionUpdate": "tool_call", "toolCallId": format!("l{at}"),
            "title": "Read the picture", "kind": "read", "status": "completed",
            "content": [{ "type": "content", "content": { "type": "image",
                "mimeType": picture["mimeType"], "data": picture["data"] } }] }),
        );
    }
    update(json!({ "sessionUpdate": "tool_call", "toolCallId": "gone",
        "title": "Read gone.png", "kind": "read", "status": "failed",
        "content": [{ "type": "content", "content": { "type": "text",
            "text": "File does not exist." } }] }));
}

/// Whether what was `said` asks for a receipt: it holds the word `receipt` itself, so "Sort the
/// receipts" is answered as anything else is.
fn asks_receipt(said: &str) -> bool {
    said.split_whitespace().any(|word| word == "receipt")
}

/// What `receipt` has the stand-in say: a change it finished, how it looked before and after
/// it in `folder` (each a film, `.mp4`, when the check recorded one there, else a picture), what
/// it checked, and what it did not.
fn receipt(folder: &std::path::Path) -> String {
    let shown = |name: &str| {
        let film = folder.join(format!("{name}.mp4"));
        match film.exists() {
            true => film,
            false => folder.join(format!("{name}.png")),
        }
    };
    format!(
        "The tab row now fades at an end where tabs are hidden, instead of cutting a tab off.\n\n\
         ![Before](<{}>) ![After](<{}>)\n\n\
         **Checked:** it builds, 9 tests, and a test that failed before the change passes \
         after it.\n\n**Not checked:** 40 tabs at once, and Windows.\n\n",
        shown("before").display(),
        shown("after").display()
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
        "sessionId": open_now(), "toolCallId": "t2", "mode": "form",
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

/// The folders a conversation opened with `params` works in besides the session's.
fn folders(params: &Value) -> Vec<String> {
    let named = params["additionalDirectories"].as_array();
    let named = named.into_iter().flatten();
    named
        .filter_map(|folder| folder.as_str().map(str::to_owned))
        .collect()
}

fn hello(ways: Value) -> Value {
    json!({
        "protocolVersion": 1,
        "agentCapabilities": { "loadSession": true, "promptCapabilities": { "image": true },
            "auth": { "logout": {}, "status": {} },
            "sessionCapabilities": { "list": {}, "close": {}, "additionalDirectories": {} } },
        "agentInfo": { "name": "stand-in", "title": "Stand-in", "version": "1.0.0" },
        "authMethods": ways,
        "_meta": { "steering": { "supported": true } },
    })
}

/// Refuses the request `id` with `code`, in these words.
fn refuse(id: &Value, code: i64, message: &str) {
    say(&json!({ "jsonrpc": "2.0", "id": id,
        "error": { "code": code, "message": message } }));
}

/// Tells of the account, as Claude's and Codex's adapters do: the one the person is
/// `signed_in` to, or that they are signed in to none.
fn account(signed_in: bool) {
    let params = match signed_in {
        true => json!({ "state": "authenticated", "accounts": [{ "active": true,
            "label": "Stand-in Plus", "email": "someone@example.com" }] }),
        false => json!({ "state": "unauthenticated", "accounts": [] }),
    };
    say(&json!({ "jsonrpc": "2.0", "method": "auth/status_update", "params": params }));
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

/// What it takes by name: two commands, and two skills named as Codex's adapter names one, with
/// the mark Codex's own program calls a skill by.
fn commands() -> Value {
    json!({ "sessionUpdate": "available_commands_update", "availableCommands": [
        { "name": "review", "description": "Review the changes" },
        { "name": "plan", "description": "Plan the work", "input": { "hint": "what to plan" } },
        { "name": "$tidy-notes", "description": "Tidy the notes in a folder" },
        { "name": "$release-notes", "description": "Write the notes for a release" },
    ] })
}
