//! The app's own tools for the agent (ADR-0030): to open a file in a tab, to read how a widget
//! is made, to see one as it will look, and to pin, arrange and take out the person's widgets.
//!
//! The agent is given them as it is given any server of tools (the Model Context Protocol): as
//! a conversation opens, the bridge names itself, started with `--tools <socket>`, as a server
//! to run (`Tools::server`). The agent starts that program and speaks to it over its input and
//! output, a JSON message a line (`serve`). It does nothing itself: it hands each call to the
//! bridge that runs the conversation, through the socket (`Tools::listen`), which asks the app
//! through the session's terminal and answers with what the app says (`desk`).

use crate::guide;
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

/// The folder the sockets are in, in the one the bridge keeps its files in.
const FOLDER: &str = "t";
/// The longest a socket's path may be, in bytes: the least of what macOS and Linux take, with
/// room for the byte that ends it.
const MOST_PATH_BYTES: usize = 103;
/// The longest a call may be, in bytes: a tool's name and a few paths.
const CALL_MOST_BYTES: u64 = 64 * 1024;
/// How long the app has to do what a call asks. It is long enough for a page to be drawn at
/// each size; after it, the app is taken to be closed.
const PATIENCE: Duration = Duration::from_secs(30);
/// How old a socket nobody listens at is before it is removed.
const LEFT: Duration = Duration::from_secs(60);
/// The tools that change nothing the person has arranged.
const SHOWS: [&str; 3] = [guide::OPEN_FILE, guide::WIDGET_GUIDE, guide::SEE_WIDGET];
/// What the agent is told when the app did not answer.
const AWAY: &str = "Northroom did not answer, so its window may be closed. The file is where you \
    saved it: tell the person its name.";
/// The versions of the protocol spoken. An agent that asks for another is offered the last.
const VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

/// One call of the agent's, and where its answer goes.
pub struct Call {
    pub tool: String,
    /// What it was given, by name.
    pub with: Value,
    pub reply: Sender<Value>,
}

/// The socket calls come in through, open while this is held.
pub struct Tools {
    socket: PathBuf,
}

impl Tools {
    /// Listens for calls at a socket of its own in the folder the bridge `keeps_in`, named
    /// `name`, or in the system's folder for passing files when that path is too long for a
    /// socket. Each call is handed to `called`.
    pub fn listen(
        keeps_in: &Path,
        name: &str,
        called: impl Fn(Call) + Clone + Send + 'static,
    ) -> io::Result<Self> {
        let short: String = name.chars().filter(|c| *c != '-').take(12).collect();
        let folders = [
            keeps_in.join(FOLDER),
            std::env::temp_dir().join(format!("northroom-{short}")),
        ];
        let folder = folders
            .into_iter()
            .find(|folder| folder.as_os_str().len() + 1 + short.len() <= MOST_PATH_BYTES)
            .ok_or(io::ErrorKind::InvalidFilename)?;
        let socket = folder.join(&short);
        let listener = open(&folder, &socket)?;
        thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let called = called.clone();
                thread::spawn(move || drop(pass_on(&stream, called)));
            }
        });
        Ok(Self { socket })
    }

    /// The server of tools the agent is given, as the Agent Client Protocol names one, or why
    /// this program can't say where it is.
    pub fn server(&self) -> io::Result<Value> {
        let program = std::env::current_exe()?;
        Ok(json!({
            "name": guide::NAME,
            "command": program,
            "args": [crate::TOOLS, self.socket],
            "env": [],
        }))
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Listens at `socket` in `folder`, which only the person can enter. The folder is a real one:
/// a link in its place could lead to anything of theirs.
fn open(folder: &Path, socket: &Path) -> io::Result<UnixListener> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    if !std::fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    clear(folder, LEFT);
    UnixListener::bind(socket)
}

/// Removes the sockets in `folder` that bridges which were killed left: nobody listens at one,
/// and it is older than `left`, so it is not one another bridge is just making.
fn clear(folder: &Path, left: Duration) {
    for found in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let about = found.metadata().ok();
        let about = about.filter(|about| about.file_type().is_socket());
        let made = about.and_then(|about| about.modified().ok());
        let old = made.is_some_and(|made| made.elapsed().is_ok_and(|age| age >= left));
        if old && UnixStream::connect(found.path()).is_err() {
            let _ = std::fs::remove_file(found.path());
        }
    }
}

/// Hands the call that comes over `stream` to `called`, and writes its answer back.
fn pass_on(mut stream: &UnixStream, called: impl Fn(Call)) -> io::Result<()> {
    let mut line = String::new();
    BufReader::new(stream.take(CALL_MOST_BYTES)).read_line(&mut line)?;
    let said: Value = serde_json::from_str(&line)?;
    let (reply, answer) = mpsc::channel();
    called(Call {
        tool: said["tool"].as_str().unwrap_or("").to_owned(),
        with: said["with"].clone(),
        reply,
    });
    let answer = answer.recv_timeout(PATIENCE);
    writeln!(stream, "{}", answer.unwrap_or_else(|_| wrong(AWAY)))
}

/// The answer to a call that could not be done, for the reason `why`.
pub fn wrong(why: &str) -> Value {
    json!({ "wrong": why })
}

// MARK: The program the agent starts

/// Serves the tools over standard input and output until the agent closes them, each call
/// answered by the bridge that listens at `socket`.
pub fn serve(socket: &Path) -> i32 {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(answer) = answer(&message, |tool, with| ask(socket, tool, with)) else {
            continue;
        };
        if writeln!(out, "{answer}")
            .and_then(|()| out.flush())
            .is_err()
        {
            break;
        }
    }
    0
}

/// Asks the bridge at `socket` to do `tool` with what it is given.
fn ask(socket: &Path, tool: &str, with: &Value) -> Value {
    let asked = || -> io::Result<Value> {
        let mut stream = UnixStream::connect(socket)?;
        writeln!(stream, "{}", json!({ "tool": tool, "with": with }))?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    asked().unwrap_or_else(|_| wrong(AWAY))
}

/// The answer to the agent's `message`, a call done by `does`. `None` for a notice.
fn answer(message: &Value, does: impl Fn(&str, &Value) -> Value) -> Option<Value> {
    let id = message.get("id").filter(|id| !id.is_null())?;
    let params = &message["params"];
    let result = match message["method"].as_str()? {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let last = VERSIONS[VERSIONS.len() - 1];
            let version = VERSIONS.into_iter().find(|version| *version == asked);
            json!({
                "protocolVersion": version.unwrap_or(last),
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": guide::NAME,
                    "title": "Northroom",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": guide::INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": listed() }),
        "tools/call" => called(params, does),
        _ => return Some(crate::wire::refusal(id)),
    };
    Some(crate::wire::result(id, result))
}

/// The tools as the agent is told of them. Each is there from the start, not found by a
/// search first (`anthropic/alwaysLoad`): an agent that must look for them does not know to.
/// The app's core holds the grid's numbers in them to its own.
pub fn listed() -> Value {
    let tool = |name: &str, title: &str, about: &str, takes: Value| {
        json!({
            "name": name,
            "title": title,
            "description": about,
            "inputSchema": takes,
            "annotations": {
                "readOnlyHint": SHOWS.contains(&name),
                "destructiveHint": false,
                "openWorldHint": false,
            },
            "_meta": { "anthropic/alwaysLoad": true },
        })
    };
    let takes = |properties: Value, required: &[&str]| {
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    };
    let file = |about: &str| {
        let path = json!({ "type": "string", "description": about });
        takes(json!({ "path": path }), &["path"])
    };
    let place = || {
        let cells = |about: &str| json!({ "type": "integer", "minimum": 0, "description": about });
        let mut place = takes(
            json!({
                "x": cells("Cells from the left."),
                "y": cells("Cells from the top."),
                "width": cells("Cells across, 6 or more."),
                "height": cells("Cells down, 5 or more."),
                "page": cells("The page of Home, 0 the first and at first in sight."),
            }),
            &["x", "y", "width", "height"],
        );
        place["description"] = json!("On Home's grid of 48 cells across and 32 down.");
        place
    };
    let widget = || file("The widget's HTML file, in the person's folder.");
    json!([
        tool(
            guide::OPEN_FILE,
            "Open in a tab",
            "Show the person a file in Northroom: a page, picture, table, PDF, film or code. It \
             opens in a tab beside the one they are in and waits there, so it never interrupts \
             them. Use this instead of `open` or a browser.",
            file("The file, in the person's folder."),
        ),
        tool(
            guide::WIDGET_GUIDE,
            "Read how widgets are made",
            "How a Northroom widget is made: its size, the theme's colours, reading files, and \
             how it keeps data, which is not the usual way. Read it before you write or change \
             one.",
            takes(json!({}), &[]),
        ),
        tool(
            guide::SEE_WIDGET,
            "See a widget",
            "See a widget's HTML file as Northroom will show it, in the person's theme: pictures \
             of it small, at a usual size and wide, with what is cut off and any script error. \
             Only what is near the size you pin it at has to be right.",
            widget(),
        ),
        tool(
            guide::PIN_WIDGET,
            "Pin a widget",
            "Pin a widget's HTML file to Home, in a free place or in the one you give. It shows there \
             and not while a file or conversation is open, so tell the person where it is. Do it \
             when the person asked for a widget and see_widget shows that it looks right. A page \
             of Home has up to eight, and there are up to five pages. Pinned already, it goes to the place you give. Answers with what is pinned now.",
            takes(
                json!({
                    "path": {
                        "type": "string",
                        "description": "The widget's HTML file, in the person's folder.",
                    },
                    "place": place(),
                }),
                &["path"],
            ),
        ),
        tool(
            guide::UNPIN_WIDGET,
            "Take a widget out",
            "Take a widget out of Home, when the person asks for that. Its file and its data \
             stay.",
            widget(),
        ),
        tool(
            guide::ARRANGE_WIDGETS,
            "Arrange the widgets",
            "See what is pinned, or change how it is arranged when the person asks for that: the \
             place, size and background of each, the space between them, or whether they show. \
             What you leave out stays as it is, and with nothing given nothing changes. Answers \
             with how it is now.",
            takes(
                json!({
                    "widgets": {
                        "type": "array",
                        "description": "Those to change, each with its new place, background or \
                            both. No two may overlap.",
                        "items": takes(
                            json!({
                                "path": { "type": "string" },
                                "place": place(),
                                "background": {
                                    "type": "string",
                                    "description": "What it stands on: \"theme\" (at first), \
                                        \"glass\", \"solid\", \"none\", or any CSS background, \
                                        such as a colour, a gradient or url('picture.jpg') beside \
                                        the page. It goes over the page's own.",
                                },
                            }),
                            &["path"],
                        ),
                    },
                    "space": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 48,
                        "description": "Points between two widgets.",
                    },
                    "hidden": { "type": "boolean" },
                }),
                &[],
            ),
        ),
    ])
}

/// What a call of the agent's comes to.
fn called(params: &Value, does: impl Fn(&str, &Value) -> Value) -> Value {
    let tool = params["name"].as_str().unwrap_or("");
    if tool == guide::WIDGET_GUIDE {
        return said(guide::GUIDE, false);
    }
    let nothing = json!({});
    let with = params.get("arguments").filter(|with| with.is_object());
    let with = with.unwrap_or(&nothing);
    let names_file = with["path"]
        .as_str()
        .is_some_and(|path| !path.trim().is_empty());
    let done = match tool {
        guide::ARRANGE_WIDGETS => does(tool, with),
        guide::OPEN_FILE | guide::SEE_WIDGET | guide::PIN_WIDGET | guide::UNPIN_WIDGET => {
            match names_file {
                true => does(tool, with),
                false => wrong("Name the file with `path`."),
            }
        }
        _ => wrong("Northroom has no such tool."),
    };
    if let Some(why) = done["wrong"].as_str() {
        return said(why, true);
    }
    match tool {
        guide::SEE_WIDGET => seen(&done),
        guide::OPEN_FILE => said(
            "It is open in a tab beside the one the person is in, marked as new.",
            false,
        ),
        _ => said(&format!("Done. The widgets are now: {done}"), false),
    }
}

fn said(text: &str, wrong: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": wrong })
}

/// The pictures of a widget the app `drew`, each under the size it is of, and what is wrong
/// at that size. The files they are in were made for this, and go once they are read.
fn seen(drew: &Value) -> Value {
    let mut content = Vec::new();
    for picture in drew["pictures"].as_array().into_iter().flatten() {
        let Some(file) = picture["file"].as_str() else {
            continue;
        };
        let bytes = std::fs::read(file);
        let _ = std::fs::remove_file(file);
        let Ok(bytes) = bytes else { continue };
        content.push(json!({ "type": "text", "text": about(picture) }));
        content.push(json!({
            "type": "image",
            "data": base64(&bytes),
            "mimeType": "image/png",
        }));
    }
    if content.is_empty() {
        return said("No picture could be made of it.", true);
    }
    for error in drew["errors"].as_array().into_iter().flatten() {
        let error = error.as_str().unwrap_or("");
        content.push(json!({ "type": "text", "text": format!("The page reported: {error}") }));
    }
    json!({ "content": content, "isError": false })
}

/// What a picture is of: the size, when a widget is that size, and what of it is out of sight.
fn about(picture: &Value) -> String {
    let points = |name: &str| picture[name].as_u64().unwrap_or(0);
    let mut about = format!("{} × {}", points("width"), points("height"));
    if let Some(when) = picture["when"].as_str() {
        about.push_str(&format!(", {when}"));
    }
    for (over, way) in [("below", "below its foot"), ("beside", "past its side")] {
        if points(over) > 0 {
            about.push_str(&format!(
                ". {} points of the page are {way}, out of sight",
                points(over)
            ));
        }
    }
    about
}

/// `bytes` in base 64, as a message of JSON holds them.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |index: usize| u32::from(three.get(index).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for place in 0..4 {
            text.push(if place <= three.len() {
                char::from(LETTERS[(bits >> (18 - 6 * place) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str, path: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": tool, "arguments": { "path": path } } })
    }

    fn never(_: &str, _: &Value) -> Value {
        panic!("nothing is asked of the app")
    }

    #[test]
    fn an_agent_is_told_where_it_is_and_what_it_can_call() {
        let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" } });
        let told = answer(&hello, never).expect("an answer");
        assert_eq!(told["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(told["result"]["instructions"], guide::INSTRUCTIONS);
        // One that speaks a version not known here is offered the last that is.
        let newer = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2031-01-01" } });
        let told = answer(&newer, never).expect("an answer");
        assert_eq!(told["result"]["protocolVersion"], "2025-11-25");

        let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        let tools = answer(&list, never).expect("an answer")["result"]["tools"].clone();
        let names: Vec<&str> = tools
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| tool["name"].as_str().expect("a name"))
            .collect();
        assert_eq!(
            names,
            [
                guide::OPEN_FILE,
                guide::WIDGET_GUIDE,
                guide::SEE_WIDGET,
                guide::PIN_WIDGET,
                guide::UNPIN_WIDGET,
                guide::ARRANGE_WIDGETS
            ]
        );
        // What it is told names each of them it has to call by itself.
        for name in names {
            assert!(guide::INSTRUCTIONS.contains(name), "{name}");
        }
        // A notice is not answered, and what is not offered is refused.
        let notice = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(answer(&notice, never), None);
        let other = json!({ "jsonrpc": "2.0", "id": 3, "method": "server/discover" });
        assert!(answer(&other, never).expect("an answer")["error"].is_object());
    }

    #[test]
    fn a_call_is_done_by_the_app_and_says_what_came_of_it() {
        let text = |answer: Option<Value>| {
            let result = answer.expect("an answer")["result"].clone();
            let text = result["content"][0]["text"].as_str().expect("text");
            (text.to_owned(), result["isError"] == true)
        };
        // The guide is the program's own to give.
        let (guide, wrong_) = text(answer(&call(guide::WIDGET_GUIDE, Value::Null), never));
        assert!(guide.contains("window.__nr.sql") && !wrong_);
        // A file that is not named is asked for, and the app is not.
        for unnamed in [Value::Null, json!(" ")] {
            assert!(text(answer(&call(guide::PIN_WIDGET, unnamed), never)).1);
        }
        assert!(text(answer(&call("rm", json!("a")), never)).1);
        let does = |tool: &str, with: &Value| {
            assert_eq!((tool, &with["path"]), (guide::OPEN_FILE, &json!("a.html")));
            json!({})
        };
        assert!(!text(answer(&call(guide::OPEN_FILE, json!("a.html")), does)).1);
        let full = |_: &str, _: &Value| wrong("Eight are pinned.");
        let told = text(answer(&call(guide::PIN_WIDGET, json!("a.html")), full));
        assert_eq!(told, ("Eight are pinned.".to_owned(), true));
        // What is pinned is asked for with nothing given.
        let asks = json!({ "id": 4, "method": "tools/call",
            "params": { "name": guide::ARRANGE_WIDGETS } });
        let none = |_: &str, with: &Value| {
            assert_eq!(with, &json!({}));
            json!({ "widgets": [] })
        };
        let told = text(answer(&asks, none));
        assert_eq!(
            told,
            (
                r#"Done. The widgets are now: {"widgets":[]}"#.to_owned(),
                false
            )
        );
    }

    #[test]
    fn a_widget_is_seen_as_pictures_that_are_read_once() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("one.png");
        std::fs::write(&file, b"png").expect("a picture");
        let drew = json!({
            "pictures": [
                { "file": file, "width": 320, "height": 300, "when": "sharing the stack",
                  "below": 40, "beside": 0 },
                { "file": folder.path().join("none.png"), "width": 1, "height": 1 },
            ],
            "errors": ["x is not defined"],
        });
        let content = seen(&drew)["content"].clone();
        assert_eq!(
            content[0]["text"],
            "320 × 300, sharing the stack. 40 points of the page are below its foot, out of sight"
        );
        assert_eq!(content[1]["data"], "cG5n");
        assert_eq!(content[2]["text"], "The page reported: x is not defined");
        assert_eq!(content.as_array().map(Vec::len), Some(3));
        assert!(!file.exists());
        assert_eq!(seen(&json!({}))["isError"], true);
    }

    #[test]
    fn bytes_are_written_in_base_64() {
        for (bytes, text) in [("", ""), ("M", "TQ=="), ("Ma", "TWE="), ("Man", "TWFu")] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
        assert_eq!(
            base64(&[255, 239, 190, 251]),
            "/+++w==".replace("w==", "+w==")
        );
    }

    #[test]
    fn a_call_goes_through_the_socket_and_back() {
        let folder = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in("/tmp")
            .expect("folder");
        let does = |call: Call| {
            let said = format!("{} {}", call.tool, call.with["path"]);
            let _ = call.reply.send(json!({ "did": said }));
        };
        let tools = Tools::listen(folder.path(), "0a1b-2c3d-4e5f-6071", does).expect("listening");
        let socket = tools.socket.clone();
        assert_eq!(socket, folder.path().join("t/0a1b2c3d4e5f"));
        assert_eq!(
            ask(&socket, "open_file", &json!({ "path": "a b.html" }))["did"],
            r#"open_file "a b.html""#
        );
        let server = tools.server().expect("a server");
        assert_eq!(server["args"], json!([crate::TOOLS, socket]));

        // A socket a killed bridge left is cleared; one in use is not.
        let left = folder.path().join("t/left");
        drop(UnixListener::bind(&left).expect("bound"));
        let other = Tools::listen(folder.path(), "ffff", does).expect("listening");
        assert!(left.exists(), "it may be one just being made");
        // A program another test is just starting holds every open socket until it runs.
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while left.exists() && std::time::Instant::now() < until {
            clear(&folder.path().join("t"), Duration::ZERO);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!left.exists() && socket.exists());
        drop((tools, other));
        assert!(!socket.exists());
        // With nobody there, the agent is told so.
        assert_eq!(ask(&socket, "open_file", &json!({})), wrong(AWAY));
    }

    /// What stands where the sockets go may lead to the person's own files.
    #[test]
    fn a_link_is_not_followed_and_only_a_socket_is_ever_removed() {
        let theirs = tempfile::tempdir().expect("theirs");
        let kept = theirs.path().join("kept");
        std::fs::write(&kept, "").expect("a file");
        std::fs::set_permissions(theirs.path(), std::fs::Permissions::from_mode(0o755))
            .expect("open to all");
        let folder = tempfile::tempdir().expect("folder");
        let link = folder.path().join("t");
        std::os::unix::fs::symlink(theirs.path(), &link).expect("a link");
        assert!(open(&link, &link.join("s")).is_err());
        let refused = Tools::listen(folder.path(), "s", |_| {}).err();
        assert_eq!(
            refused.map(|why| why.kind()),
            Some(io::ErrorKind::NotADirectory)
        );
        let mode = std::fs::metadata(theirs.path()).expect("about");
        assert_eq!(mode.permissions().mode() & 0o777, 0o755);
        clear(theirs.path(), Duration::ZERO);
        assert!(kept.exists());
    }
}
