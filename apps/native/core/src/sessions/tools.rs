//! The app's own tools, as the agent of a conversation calls them (ADR-0030): the bridge asks
//! for each through the session's terminal (`northroom_bridge::desk`), and is answered with an
//! order. A file is opened in a tab that waits (`Opening::Behind`); a widget to look at is left
//! for the shell to draw (`take_looks`); and the stack of widgets is changed as its menu and a
//! drag change it, and told as it then is.
//!
//! Only a session whose agent the app's bridge runs here is listened to: any program can write
//! the same words to its terminal.
//!
//! What is said here is for the agent to read, and it is not the interface's: it is English.

use crate::columns::{Arrangement, Columns, Opening, WidgetAction};
use crate::ffi::with_columns;
use crate::terminal::Terminal;
use crate::window::widgets::Side;
use crate::Relock;
use northroom_bridge::order::Order;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How old a request may be. A keeper made before the bridge had tools says a session's last
/// reports again as the app comes back to it, and what was asked then was done then.
const FRESH: Duration = Duration::from_secs(30);

const OUTSIDE: &str = "There is no such file in the folder the person has open in Northroom.";
const NOT_SHOWN: &str = "Northroom can't show that kind of file.";
const NOT_A_PAGE: &str =
    "A widget is one HTML file in the folder the person has open in Northroom, \
    and there is none there.";
const FULL: &str = "Four widgets are pinned, which is the most there can be. Ask the person which \
    to take out, then use unpin_widget. Pinned now: ";
const NOT_PINNED: &str = "That is not pinned.";
const NONE_PINNED: &str = "No widget is pinned.";
const NOT_THE_STACK: &str =
    "`stack` has to name every pinned widget once, and `share` and `width` \
    be numbers from 0 up. Nothing was changed. Pinned now: ";

/// What the bridge asks, as it writes it (`northroom_bridge::desk`).
#[derive(Deserialize)]
struct Asked {
    request: u64,
    at: u64,
    #[serde(flatten)]
    does: Does,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "tool", content = "with", rename_all = "snake_case")]
enum Does {
    OpenFile { path: PathBuf },
    SeeWidget { path: PathBuf },
    PinWidget { path: PathBuf },
    UnpinWidget { path: PathBuf },
    ArrangeWidgets(Arrange),
}

#[derive(Debug, Default, Deserialize, PartialEq)]
struct Arrange {
    stack: Option<Vec<Placed>>,
    side: Option<Side>,
    width: Option<f64>,
    hidden: Option<bool>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Placed {
    path: PathBuf,
    share: Option<f64>,
}

/// A widget an agent asks to see, for the shell to draw and `answer`.
pub struct Look {
    pub path: PathBuf,
    request: u64,
    terminal: Terminal,
}

/// How a widget looks at one size.
pub struct Seen {
    /// Its size in points, and when a widget has it.
    pub width: u32,
    pub height: u32,
    pub when: &'static str,
    /// How much of the page is out of sight, in points: below its foot and past its side.
    pub below: u32,
    pub beside: u32,
    /// The picture, as a PNG file holds it.
    pub png: Vec<u8>,
}

static LOOKS: Mutex<Vec<Look>> = Mutex::new(Vec::new());

/// The widgets agents asked to see since this was last asked, for the shell to draw.
pub fn take_looks() -> Vec<Look> {
    std::mem::take(&mut *LOOKS.relock())
}

impl Look {
    /// Answers with how the widget looks and the `errors` its scripts reported, or why it
    /// could not be drawn.
    pub fn answer(self, drew: Result<(Vec<Seen>, Vec<String>), String>) {
        let done = drew.and_then(|(seen, errors)| told(&seen, &errors, self.request));
        reply(&self.terminal, self.request, done);
    }
}

/// `seen` as the bridge is told of it: each picture in a file of its own, which the program
/// the agent asked removes as it reads it (`northroom_bridge::tools`).
fn told(seen: &[Seen], errors: &[String], request: u64) -> Result<Value, String> {
    let folder = std::env::temp_dir();
    let stamp = format!("{}-{request}", since_1970().as_micros());
    let mut pictures = Vec::with_capacity(seen.len());
    for (index, one) in seen.iter().enumerate() {
        let file = folder.join(format!("northroom-widget-{stamp}-{index}.png"));
        std::fs::write(&file, &one.png)
            .map_err(|why| format!("The picture could not be kept: {why}"))?;
        pictures.push(json!({
            "file": file,
            "width": one.width,
            "height": one.height,
            "when": one.when,
            "below": one.below,
            "beside": one.beside,
        }));
    }
    Ok(json!({ "pictures": pictures, "errors": errors }))
}

fn since_1970() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// The bridge that runs in `terminal` asks for each of `tools`. Done apart from the thread
/// that reads the terminal, which must not wait for the window's tabs.
pub(crate) fn asked(terminal: Terminal, tools: Vec<String>) {
    if !terminal.runs_here() || !terminal.bridged() {
        return;
    }
    std::thread::spawn(move || {
        for tool in tools {
            does(&terminal, &tool);
        }
    });
}

fn does(terminal: &Terminal, tool: &str) {
    let Some(Asked { request, does, .. }) = read(tool, since_1970()) else {
        return;
    };
    let done = match does {
        Does::OpenFile { path } => in_drive(|columns| open(columns, &path)),
        Does::PinWidget { path } => in_drive(|columns| pin(columns, &path)),
        Does::UnpinWidget { path } => in_drive(|columns| unpin(columns, &path)),
        Does::ArrangeWidgets(to) => in_drive(|columns| arrange(columns, to)),
        Does::SeeWidget { path } => match in_drive(|columns| page(columns, &path)) {
            Ok(_) => {
                LOOKS.relock().push(Look {
                    path,
                    request,
                    terminal: terminal.same(),
                });
                return crate::notify_changed();
            }
            Err(why) => Err(why),
        },
    };
    crate::notify_changed();
    reply(terminal, request, done);
}

/// Runs `action` on the drive the window shows, or says that it shows none.
fn in_drive<T>(action: impl FnOnce(&mut Columns) -> Result<T, String>) -> Result<T, String> {
    with_columns(action).unwrap_or_else(|| Err("No folder is open in Northroom.".to_owned()))
}

/// What `tool` asks at `now`. `None` for one that does not read as a request, or is old.
fn read(tool: &str, now: Duration) -> Option<Asked> {
    let asked: Asked = serde_json::from_str(tool).ok()?;
    let age = now.saturating_sub(Duration::from_millis(asked.at));
    (age <= FRESH).then_some(asked)
}

fn reply(terminal: &Terminal, request: u64, done: Result<Value, String>) {
    let done = done.unwrap_or_else(|why| json!({ "wrong": why }));
    terminal.order(&Order::Done { request, done });
}

/// Opens the file at `path` in a tab beside the one in use, marked until the person goes to it.
fn open(columns: &mut Columns, path: &Path) -> Result<Value, String> {
    let outside = |_| OUTSIDE.to_owned();
    columns.workspace().id_at(path).map_err(outside)?;
    columns
        .open_from_outside(path, Opening::Behind)
        .map_err(outside)?;
    match columns.shows(path) {
        true => Ok(json!({})),
        false => Err(NOT_SHOWN.to_owned()),
    }
}

/// The page at `path` by its id, and what can be done with it as a widget.
fn page(columns: &mut Columns, path: &Path) -> Result<(String, WidgetAction), String> {
    let id = columns.workspace().id_at(path).ok();
    id.and_then(|id| columns.widget_action(&id).map(|action| (id, action)))
        .ok_or_else(|| NOT_A_PAGE.to_owned())
}

/// Pins the page at `path` under the others. One pinned already is left as it is.
fn pin(columns: &mut Columns, path: &Path) -> Result<Value, String> {
    let (id, action) = page(columns, path)?;
    match action {
        WidgetAction::Pin => columns.change_widget(&id, WidgetAction::Pin),
        WidgetAction::Remove => {}
        WidgetAction::Full => return Err(format!("{FULL}{}", stack(columns))),
    }
    Ok(stack(columns))
}

fn unpin(columns: &mut Columns, path: &Path) -> Result<Value, String> {
    match page(columns, path)? {
        (id, WidgetAction::Remove) => columns.change_widget(&id, WidgetAction::Remove),
        (_, WidgetAction::Pin | WidgetAction::Full) => return Err(NOT_PINNED.to_owned()),
    }
    Ok(stack(columns))
}

/// Arranges the stack as the agent asks; asked for nothing, it only says how it is.
fn arrange(columns: &mut Columns, to: Arrange) -> Result<Value, String> {
    if to == Arrange::default() {
        return Ok(stack(columns));
    }
    if columns.widgets().is_empty() {
        return Err(NONE_PINNED.to_owned());
    }
    let mut id = |placed: Placed| {
        let id = columns.workspace().id_at(&placed.path).unwrap_or_default();
        (id, placed.share)
    };
    let arrangement = Arrangement {
        stack: to
            .stack
            .map(|stack| stack.into_iter().map(&mut id).collect()),
        side: to.side,
        width: to.width,
        hidden: to.hidden,
    };
    match columns.arrange_widgets(arrangement) {
        true => Ok(stack(columns)),
        false => Err(format!("{NOT_THE_STACK}{}", stack(columns))),
    }
}

/// How the widgets are arranged, as the agent is told and as it says how they are to be.
fn stack(columns: &Columns) -> Value {
    let pages = columns.widgets().iter();
    let stack: Vec<Value> = pages
        .map(|page| json!({ "path": page.path, "share": page.weight }))
        .collect();
    match columns.widget_dock() {
        Some((size, hidden)) => json!({
            "stack": stack,
            "side": size.side,
            "width": size.width,
            "hidden": hidden,
        }),
        None => json!({ "stack": stack }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::widgets;
    use crate::workspace::Workspace;
    use northroom_bridge::guide;

    #[test]
    fn a_request_is_read_and_an_old_one_is_not() {
        let now = Duration::from_millis(1_766_430_000_000);
        let asks = |at: u64| {
            format!(
                r#"{{"request":3,"at":{at},"tool":"open_file","with":{{"path":"/a/\u00c9t\u00e9.html"}}}}"#
            )
        };
        let asked = read(&asks(1_766_429_999_000), now).expect("read");
        assert_eq!(asked.request, 3);
        assert_eq!(
            asked.does,
            Does::OpenFile {
                path: "/a/Été.html".into()
            }
        );
        assert!(read(&asks(1_766_429_900_000), now).is_none());
        // A clock set back since is not an old request.
        assert!(read(&asks(1_766_430_009_000), now).is_some());
        for other in [
            "",
            "{}",
            r#"{"request":3,"at":1766430000000,"tool":"rm","with":{"path":"/a"}}"#,
        ] {
            assert!(read(other, now).is_none(), "{other}");
        }
    }

    /// A drive with `pages`, each a file of its own.
    fn drive(pages: &[&str]) -> (tempfile::TempDir, tempfile::TempDir, Columns) {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        for name in pages {
            std::fs::write(root.path().join(name), "words").expect("a file");
        }
        let drive = Workspace::open(root.path(), metadata.path()).expect("open");
        (root, metadata, Columns::open(drive).expect("columns"))
    }

    #[test]
    fn a_file_opens_in_a_tab_that_waits_and_only_from_the_drive() {
        let (root, _metadata, mut columns) = drive(&["Notes.txt"]);
        let notes = root.path().join("Notes.txt");
        assert_eq!(open(&mut columns, &notes), Ok(json!({})));
        assert!(columns.shows(&notes));
        assert!(
            columns.opened().is_none(),
            "the tab in use is left as it was"
        );
        let none = root.path().join("None.html");
        assert_eq!(open(&mut columns, &none), Err(OUTSIDE.into()));
        let elsewhere = tempfile::tempdir().expect("folder");
        let outside = elsewhere.path().join("a.html");
        std::fs::write(&outside, "").expect("a page");
        assert_eq!(open(&mut columns, &outside), Err(OUTSIDE.into()));
        assert_eq!(pin(&mut columns, &outside), Err(NOT_A_PAGE.into()));
        assert_eq!(pin(&mut columns, &notes), Err(NOT_A_PAGE.into()));
    }

    #[test]
    fn an_agent_pins_arranges_and_takes_out_widgets() {
        let pages = [
            "One.html",
            "Two.html",
            "Three.html",
            "Four.html",
            "Five.html",
        ];
        let (root, metadata, mut columns) = drive(&pages);
        let at = |name: &str| root.path().join(name);
        let names = |told: &Value| -> Vec<String> {
            let stack = told["stack"].as_array().expect("a stack").iter();
            let name = |one: &Value| one["path"].as_str()?.rsplit('/').next().map(str::to_owned);
            stack.filter_map(name).collect()
        };
        let asks = |with: Value| serde_json::from_value::<Arrange>(with).expect("asks");
        let left = || asks(json!({ "side": "left" }));
        assert_eq!(
            arrange(&mut columns, asks(json!({}))),
            Ok(json!({ "stack": [] }))
        );
        assert_eq!(arrange(&mut columns, left()), Err(NONE_PINNED.into()));

        pin(&mut columns, &at("One.html")).expect("pinned");
        // Pinned again, it stays as it is.
        let told = pin(&mut columns, &at("One.html")).expect("pinned");
        assert_eq!(names(&told), ["One.html"]);
        assert_eq!(
            (&told["side"], &told["hidden"]),
            (&json!("right"), &json!(false))
        );
        let told = pin(&mut columns, &at("Two.html")).expect("pinned");
        assert_eq!(names(&told), ["One.html", "Two.html"]);

        let to = asks(json!({ "side": "left", "width": 9000, "stack": [
            { "path": at("Two.html"), "share": 3 }, { "path": at("One.html") }] }));
        let told = arrange(&mut columns, to).expect("arranged");
        assert_eq!(names(&told), ["Two.html", "One.html"]);
        assert_eq!(
            (&told["side"], &told["width"]),
            (&json!("left"), &json!(520.0))
        );
        assert_eq!(told["stack"][0]["share"], 3.0);
        // What is not said stays, and nothing is done by half.
        let hidden = arrange(&mut columns, asks(json!({ "hidden": true }))).expect("hidden");
        assert_eq!(
            (&hidden["hidden"], &hidden["side"]),
            (&json!(true), &json!("left"))
        );
        for not in [
            json!([{ "path": at("One.html") }]),
            json!([{ "path": at("One.html") }, { "path": at("One.html") }]),
            json!([{ "path": at("One.html"), "share": -1 }, { "path": at("Two.html") }]),
        ] {
            let to = asks(json!({ "side": "right", "stack": not }));
            assert!(arrange(&mut columns, to).is_err());
            assert_eq!(stack(&columns), hidden);
        }
        // It is kept as the person's own arranging is.
        let again = Workspace::open(root.path(), metadata.path()).expect("open");
        assert_eq!(stack(&Columns::open(again).expect("columns")), hidden);

        // One pinned shows the stack.
        for name in ["Three.html", "Four.html"] {
            let told = pin(&mut columns, &at(name)).expect("pinned");
            assert_eq!(told["hidden"], false);
        }
        let full = pin(&mut columns, &at("Five.html")).expect_err("full");
        assert!(full.starts_with(FULL) && full.contains("Four.html"));
        // One can be looked at though there is no room for it.
        assert!(page(&mut columns, &at("Five.html")).is_ok());
        assert_eq!(
            unpin(&mut columns, &at("Five.html")),
            Err(NOT_PINNED.into())
        );
        let told = unpin(&mut columns, &at("Two.html")).expect("taken out");
        assert_eq!(names(&told), ["One.html", "Three.html", "Four.html"]);
        assert!(at("Two.html").exists());
    }

    #[test]
    fn a_picture_is_left_in_a_file_for_the_agent() {
        let seen = Seen {
            width: 320,
            height: 300,
            when: "sharing the stack",
            below: 4,
            beside: 0,
            png: b"png".to_vec(),
        };
        let told = told(&[seen], &["x is not defined".to_owned()], 7).expect("told");
        let file = told["pictures"][0]["file"].as_str().expect("a file");
        assert_eq!(std::fs::read(file).expect("the picture"), b"png");
        std::fs::remove_file(file).expect("removed");
        assert_eq!(told["pictures"][0]["below"], 4);
        assert_eq!(told["errors"][0], "x is not defined");
    }

    /// The guide is the bridge's to say and the app's to keep to.
    #[test]
    fn the_guide_says_the_sizes_and_colours_widgets_have() {
        let guide = guide::GUIDE;
        let (least_width, least_height) = widgets::LEAST_PAGE;
        for said in [
            format!("{} points wide", widgets::WIDTH),
            format!("goes from {least_width} to"),
            format!("down to {least_height} points each"),
            format!("{least_width} × {least_height}"),
        ] {
            assert!(guide.contains(&said), "{said}");
        }
        assert_eq!(widgets::LIMIT, 4);
        assert!(guide.contains("up to four share it"));
        let names: Vec<&str> = crate::theme::Token::ALL
            .iter()
            .map(|token| token.name())
            .collect();
        let mut told = 0;
        for after in guide.split("--nr-").skip(1) {
            let end = after.find(|c: char| !c.is_ascii_lowercase() && c != '-');
            let name = after[..end.unwrap_or(after.len())].trim_end_matches('-');
            assert!(names.contains(&name), "--nr-{name}");
            told += 1;
        }
        assert!(told > 10);
    }
}
