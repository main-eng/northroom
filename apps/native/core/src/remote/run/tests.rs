use super::*;
use crate::remote::alike::tests::Worn;
use crate::remote::pages::{Drawn, Pages};
use crate::remote::protocol::{Item, Listing, Piece, Stamp, Wrote};
use crate::remote::screen::Run;
use crate::remote::service::Ends;
use crate::remote::tables::{Head, Row};
use crate::terminal::activity::Activity;
use crate::terminal::Extent;
use northroom_link::{Address, Client, Lane};
use std::net::SocketAddr;

const WAIT: Duration = Duration::from_secs(10);

/// A file said with an order: its name and what it holds.
type Brought = (String, Vec<u8>);

/// One terminal whose screen shows whatever was last typed into it.
#[derive(Clone, Default)]
pub(crate) struct OneTerminal {
    pub(crate) typed: Arc<Mutex<Vec<String>>>,
    /// The sizes it was fitted to, as "session columns x lines".
    pub(crate) fitted: Arc<Mutex<Vec<String>>>,
    /// The sessions that got their own size back.
    pub(crate) freed: Arc<Mutex<Vec<String>>>,
    /// The sessions it was asked to end.
    pub(crate) ended: Arc<Mutex<Vec<String>>>,
    /// The folders it was asked to start a session in; empty for the top of its drive.
    pub(crate) started_in: Arc<Mutex<Vec<String>>>,
    /// What its page holds once it was written, and how many times it was.
    pub(crate) page: Arc<Mutex<(Option<Vec<u8>>, u64)>>,
    /// The HTML file its "index.html" (`h1`) runs as a live page, when it has one.
    pub(crate) live_page: Arc<Mutex<Option<PathBuf>>>,
    following: Arc<Mutex<Vec<Sink>>>,
    /// The folder its session's log is in, as the bridge keeps it, when the session is the
    /// conversation `c1`; what the bridge was ordered; and the files said with that.
    pub(crate) logged: Arc<Mutex<Option<PathBuf>>>,
    pub(crate) ordered: Arc<Mutex<Vec<northroom_bridge::order::Order>>>,
    pub(crate) brought: Arc<Mutex<Vec<Brought>>>,
    logs: Arc<Follows>,
    /// The folder it shows to other computers as its drive, when it has one.
    pub(crate) drive: Arc<Mutex<Option<PathBuf>>>,
    /// No listing of the drive leaves while a test holds this.
    pub(crate) lists_slowly: Arc<Mutex<()>>,
    views: Arc<Views>,
    /// How its drive looks.
    pub(crate) look: Arc<Mutex<DriveLook>>,
    /// Its drive as its window shows it, when it has one: whose tabs the other computers show.
    pub(crate) window: Arc<Mutex<Option<Columns>>>,
    /// How its Northroom looks.
    pub(crate) worn: Worn,
    /// What a new session of its can start with, and the files that were opened there.
    pub(crate) offers: Arc<Mutex<Starts>>,
    pub(crate) opened: Arc<Mutex<Vec<PathBuf>>>,
    /// Why it makes no change to its drive.
    pub(crate) refuses: Arc<Mutex<String>>,
    /// The session it starts when it is asked for one; none when `None`.
    pub(crate) starts: Arc<Mutex<Option<String>>>,
    /// The links of its computer to others, where the person's devices are a set, and the
    /// computers it let go of.
    pub(crate) reach: Arc<Mutex<Weak<Reach>>>,
    pub(crate) let_go: Arc<Mutex<Vec<String>>>,
}

/// `direct`, the addresses a computer of a test tells the others, at this machine's own.
pub(crate) fn on_this_machine(direct: &mut [String]) {
    for address in direct.iter_mut() {
        if let Some((_, port)) = address.rsplit_once(':') {
            *address = format!("127.0.0.1:{port}");
        }
    }
}

impl OneTerminal {
    /// One whose Northroom looks as `worn` does.
    #[cfg(unix)]
    pub(crate) fn wearing(worn: Worn) -> Self {
        Self {
            worn,
            ..Self::default()
        }
    }

    /// What its page holds.
    pub(crate) fn page(&self) -> Vec<u8> {
        let held = self.page.relock().0.clone();
        held.unwrap_or_else(|| b"# Notes of the far machine\n".to_vec())
    }

    /// Something there writes `bytes` as the page.
    pub(crate) fn rewrite(&self, bytes: &[u8]) {
        let mut page = self.page.relock();
        *page = (Some(bytes.to_vec()), page.1 + 1);
    }

    /// The session writes `bytes`, as whoever follows it hears.
    pub(crate) fn writes(&self, bytes: &[u8]) {
        for sink in self.following.relock().iter() {
            sink(bytes);
        }
    }
}

impl Desk for OneTerminal {
    fn reach(&self) -> Option<Arc<Reach>> {
        self.reach.relock().upgrade()
    }

    fn set_changed(&self) {
        if let Some(reach) = self.reach() {
            std::thread::spawn(move || reach.say_set());
        }
    }

    fn let_go_of(&self, key: &str) {
        let key = key.to_owned();
        self.let_go.relock().push(key.clone());
        if let Some(reach) = self.reach() {
            std::thread::spawn(move || reach.forget(&key));
        }
    }

    fn sessions(&self) -> Vec<Running> {
        vec![Running {
            id: "s1".to_owned(),
            name: "Build".to_owned(),
            folder: "Work".to_owned(),
            doing: String::new(),
            agent: "Claude Code".to_owned(),
            question: String::new(),
            activity: Activity::NeedsYou,
        }]
    }

    fn screen(&self, _session: &str) -> Option<Screen> {
        Some(Screen {
            columns: 48,
            lines: 30,
            ink: "#ffffff".to_owned(),
            ground: "#000000".to_owned(),
            rows: vec![vec![Run {
                text: self.typed.relock().join(" "),
                ..Default::default()
            }]],
            cursor: None,
        })
    }

    fn fit(&self, session: &str, grid: Option<GridSize>) {
        if let Some(grid) = grid {
            self.fitted
                .relock()
                .push(format!("{session} {}x{}", grid.columns, grid.lines));
        } else {
            self.freed.relock().push(session.to_owned());
        }
    }

    fn describe(&self, row: &mut crate::remote::protocol::Session) {
        row.bridge = self.logged.relock().is_some().then(|| "c1".to_owned());
        let drive = self.drive.relock().clone();
        row.works_in = drive
            .iter()
            .map(|drive| drive.join("src").to_str().unwrap().to_owned())
            .collect();
    }

    fn find(&self, path: &str) -> Option<(bool, Stamp)> {
        found_at(path)
    }

    fn home(&self) -> Option<String> {
        let drive = self.drive.relock();
        Some(drive.as_ref()?.to_str()?.to_owned())
    }

    fn checks(&self, _session: &str) -> Option<crate::sessions::conversation::gap::Checks> {
        let drive = self.drive.relock().clone()?;
        crate::sessions::conversation::gap::find(&drive.join("src"), &drive)
    }

    fn wearer(&self) -> Option<&dyn Wearer> {
        Some(&self.worn)
    }

    fn drive_look(&self) -> Option<DriveLook> {
        Some(self.look.relock().clone())
    }

    fn walk(&self, dot_names: DotNames) -> Option<(PathBuf, Walk)> {
        let drive = self.drive.relock().clone()?;
        let walk = Walk::start(drive.clone(), dot_names, || ());
        Some((drive, walk))
    }

    fn starts(&self) -> Option<Arc<Starts>> {
        Some(Arc::new(self.offers.relock().clone()))
    }

    fn start_with(&self, agent: &str, option: &str, value: &str) {
        self.offers.relock().pick(agent, option, value);
    }

    fn opened_since(&self, count: usize) -> (Vec<PathBuf>, usize) {
        let opened = self.opened.relock();
        let since = opened.get(count..).unwrap_or_default();
        (since.to_vec(), opened.len())
    }

    fn tabs(&self) -> Option<Vec<SharedTab>> {
        self.window.relock().as_mut().map(Columns::tabs_to_tell)
    }

    fn take_tabs(&self, was: Vec<SharedTab>, now: Vec<SharedTab>) -> bool {
        let (was, now) = (tabs_from_root(was), tabs_from_root(now));
        let mut window = self.window.relock();
        window
            .as_mut()
            .map(|window| window.take_tabs(was, now))
            .is_some()
    }

    fn set_drive_look(&self, look: DriveLook) -> bool {
        *self.look.relock() = look;
        true
    }

    fn order(&self, _session: &str, conversation: &str, line: &str) -> bool {
        let order = northroom_bridge::order::Order::read(line).filter(|_| conversation == "c1");
        let read = order.is_some();
        self.ordered.relock().extend(order);
        read
    }

    fn bring(&self, name: &str, bytes: &[u8]) -> Option<String> {
        self.brought
            .relock()
            .push((name.to_owned(), bytes.to_vec()));
        Some(format!("/there/{name}"))
    }

    fn log(&self, of: (&str, &str), from: u64, follower: u64, sink: LogSink) -> bool {
        let Some(keeps_in) = self.logged.relock().clone().filter(|_| of.1 == "c1") else {
            return false;
        };
        let path = northroom_bridge::log::file(&keeps_in, of.1);
        self.logs.follow(path, of.0, follower, from, sink);
        true
    }

    fn log_taken(&self, session: &str, follower: u64, upto: u64) {
        self.logs.taken(session, follower, upto);
    }

    fn leave_log(&self, session: &str, follower: u64) {
        self.logs.leave(session, follower);
    }

    fn paste(&self, _session: &str, text: &str) {
        self.typed.relock().push(text.to_owned());
    }

    fn press(&self, _session: &str, pressed: Pressed) {
        self.typed.relock().push(format!("{pressed:?}"));
    }

    fn scroll(&self, _session: &str, _lines: i32) {}

    fn end(&self, session: &str) {
        self.ended.relock().push(session.to_owned());
    }

    /// A file of its drive is written, and the page, whole in its one piece, while it is as the
    /// device says.
    fn write(
        &self,
        link: u64,
        file: &str,
        from: u64,
        bytes: &[u8],
        ends: Option<Ends>,
    ) -> Option<Wrote> {
        if let Some(path) = path_from_root(file) {
            return write_piece(&path, link, from, bytes, ends).ok();
        }
        let (true, Some(ends)) = (file == "n1" && from == 0, ends) else {
            return None;
        };
        let stamp = |desk: &Self| Stamp {
            size: desk.page().len() as u64,
            changed: 1000 + desk.page.relock().1,
        };
        if ends.was.is_some_and(|was| was != stamp(self)) {
            return Some(Wrote::Kept(stamp(self)));
        }
        self.rewrite(bytes);
        Some(Wrote::Done(stamp(self)))
    }

    fn follow(&self, _session: &str, _follower: u64, _extent: Extent, sink: Sink) -> bool {
        sink(b"state");
        self.following.relock().push(sink);
        true
    }

    fn is_full_screen(&self, _session: &str) -> bool {
        false
    }

    fn unfollow(&self, _session: &str, _follower: u64) {
        self.following.relock().clear();
    }

    fn input(&self, _session: &str, bytes: &[u8]) {
        self.typed
            .relock()
            .push(String::from_utf8_lossy(bytes).into_owned());
    }

    fn start(&self, folder: Option<&str>, command: Option<&str>) -> Option<String> {
        self.started_in
            .relock()
            .push([folder, command].map(Option::unwrap_or_default).join(" "));
        self.starts.relock().clone()
    }

    fn keys(&self, _session: &str, text: &str) {
        self.typed.relock().push(text.to_owned());
    }

    fn show_folders(&self, link: u64, folders: Vec<String>, sink: ViewSink) -> bool {
        let Some(root) = self.drive.relock().clone() else {
            return false;
        };
        let place = |folder: String| match folder.is_empty() {
            true => (folder, root.clone()),
            false => (folder.clone(), PathBuf::from(folder)),
        };
        let slow = Arc::clone(&self.lists_slowly);
        let sink: ViewSink = Box::new(move |found| {
            drop(slow.relock());
            sink(found);
        });
        self.views
            .show(link, folders.into_iter().map(place).collect(), sink);
        true
    }

    fn arrange(&self, _change: &Arrange) -> Result<(), String> {
        Err(self.refuses.relock().clone())
    }

    fn drive(&self) -> Option<PathBuf> {
        self.drive.relock().clone()
    }

    fn arranged(&self, link: u64) {
        self.views.arranged(link);
    }

    fn leave_folders(&self, link: u64) {
        self.views.leave(link);
    }

    /// Its drive is "Work": the folder "site" with one file in it, and a page.
    fn folder(&self, folder: Option<&str>) -> Option<Listing> {
        let item = |id: &str, name: &str, kind: &'static str, extension: Option<&str>| Item {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            size: (id == "n1").then(|| self.page().len() as u64),
            extension: extension.map(str::to_owned),
            changed: (id == "n1").then(|| 1000 + self.page.relock().1),
        };
        match folder {
            None => Some(Listing {
                name: "Work".to_owned(),
                items: vec![
                    item("f1", "site", "folder", None),
                    item("n1", "Notes", "page", Some("md")),
                ],
            }),
            Some("f1") => Some(Listing {
                name: "site".to_owned(),
                items: vec![item("h1", "index.html", "file", Some("html"))],
            }),
            Some(_) => None,
        }
    }

    /// The page is its words; a piece is at most 4 bytes, so it takes several to read.
    fn read(&self, file: &str, picture: Option<usize>, from: u64, length: usize) -> Option<Piece> {
        if let Some(path) = path_from_root(file) {
            return read_piece(&path, from, length).ok();
        }
        let whole = self.page();
        if file != "n1" || picture.is_some() {
            return None;
        }
        let rest = whole.get(from as usize..)?;
        Some(Piece {
            size: whole.len() as u64,
            changed: None,
            bytes: rest[..rest.len().min(length).min(4)].to_vec(),
        })
    }

    fn pages(&self, _file: &str) -> Option<Pages> {
        None
    }

    fn table(&self, _file: &str) -> Option<Vec<Head>> {
        None
    }

    fn rows(&self, _file: &str, _sheet: usize, _from: usize, _count: usize) -> Option<Vec<Row>> {
        None
    }

    fn marks(&self, _file: &str, _page: usize, _width: f64) -> Option<Vec<Drawn>> {
        None
    }

    fn live(&self, file: &str) -> Option<PathBuf> {
        if file == "h1" {
            return self.live_page.relock().clone();
        }
        // By its path, as another computer names it.
        let path = PathBuf::from(file);
        let drive = self.drive.relock().clone()?;
        (path.starts_with(drive) && path.is_file()).then_some(path)
    }
}

/// A phone that read `invite` off the screen, dialling this machine.
fn phone(invite: &Invite, secret: Secret) -> Client {
    let direct = invite
        .direct
        .iter()
        .map(|bound| SocketAddr::from(([127, 0, 0, 1], bound.port())))
        .collect();
    let address = Address {
        key: invite.key,
        relay: None,
        direct,
    };
    let permit = crate::rules::permit().expect("this computer's rules allow links");
    Client::connect(permit, secret, Relays::None, address).expect("the phone connects")
}

fn told(client: &Client) -> serde_json::Value {
    let bytes = client.receive(WAIT).expect("a message in time");
    serde_json::from_slice(&bytes).expect("JSON")
}

fn ask(client: &Client, message: &str) {
    client.send(Lane::Live, message.as_bytes().to_vec());
}

#[test]
fn a_phone_pairs_from_the_link_then_watches_and_types_over_a_real_connection() {
    let folder = tempfile::tempdir().unwrap();
    let desk = OneTerminal::default();
    let link = Link::start(folder.path(), Relays::None, "Mac".to_owned(), desk.clone()).unwrap();
    let invite = Invite::parse(&link.invite().unwrap()).expect("the link reads back");
    assert_eq!(invite.host, "Mac");

    let secret = Secret::generate();
    let client = phone(&invite, secret.clone());
    ask(
        &client,
        &format!(
            r#"{{"type":"pair","code":"{}","name":"Test phone"}}"#,
            invite.code
        ),
    );
    assert_eq!(told(&client)["type"], "welcome");
    assert_eq!(link.devices()[0].1, "Test phone");

    ask(&client, r#"{"type":"hello"}"#);
    assert_eq!(told(&client)["host"], "Mac");
    let sessions = told(&client);
    assert_eq!(sessions["sessions"][0]["activity"], "needs-you");

    ask(
        &client,
        r#"{"type":"watch","session":"s1","columns":48,"lines":30}"#,
    );
    assert_eq!(told(&client)["screen"]["rows"][0][0]["text"], "");

    // What the phone types changes the screen, and the change is sent without being asked for.
    ask(&client, r#"{"type":"type","session":"s1","text":"yes"}"#);
    ask(&client, r#"{"type":"press","session":"s1","key":"enter"}"#);
    let mut shown = String::new();
    while shown != "yes Key(Return)" {
        shown = told(&client)["screen"]["rows"][0][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
    }

    // The phone comes back later and is let in by its key alone.
    drop(client);
    let again = phone(&invite, secret);
    ask(&again, r#"{"type":"hello"}"#);
    assert_eq!(told(&again)["type"], "welcome");
}

/// A phone that read `link`'s pairing link, paired and greeted, with what it was told on
/// greeting read.
fn paired_phone(link: &Link) -> Client {
    let invite = Invite::parse(&link.invite().unwrap()).unwrap();
    let client = phone(&invite, Secret::generate());
    let pair = format!(
        r#"{{"type":"pair","code":"{}","name":"Phone"}}"#,
        invite.code
    );
    ask(&client, &pair);
    assert_eq!(told(&client)["type"], "welcome");
    ask(&client, r#"{"type":"hello"}"#);
    assert_eq!(told(&client)["type"], "welcome");
    assert_eq!(told(&client)["type"], "sessions");
    client
}

/// The rules of a computer can end its link while the app runs on (`remote::app::rules_changed`).
#[test]
fn a_terminal_a_phone_watched_has_its_own_size_once_the_whole_link_ends() {
    let folder = tempfile::tempdir().unwrap();
    let desk = OneTerminal::default();
    let link = Link::start(folder.path(), Relays::None, "Mac".to_owned(), desk.clone()).unwrap();
    let client = paired_phone(&link);
    let watch = r#"{"type":"watch","session":"s1","columns":48,"lines":30}"#;
    ask(&client, watch);
    while told(&client)["type"] != "screen" {}
    assert_eq!(*desk.fitted.relock(), ["s1 48x30"]);
    drop(link);
    let ended = Instant::now();
    while desk.freed.relock().is_empty() {
        assert!(
            ended.elapsed() < WAIT,
            "the terminal keeps the phone's size"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*desk.freed.relock(), ["s1"]);
    while client.receive(WAIT).is_some() {}
}

/// The phone shows the computer's Home, so it asks for no folder's files, and is told how Home is
/// at once and again when that changes.
#[test]
fn a_device_that_lists_no_folder_is_told_how_home_is() {
    use crate::columns::{DriveLook, KeptDock, Widget};
    use crate::window::widgets::{Background, Cells};
    let folder = tempfile::tempdir().unwrap();
    let drive = tempfile::tempdir().unwrap();
    let pinned = |name: &str| DriveLook {
        widgets: KeptDock {
            pages: vec![Widget {
                id: String::new(),
                path: PathBuf::from("/drive").join(name),
                cells: Cells::new(32, 0, 16, 32),
                background: Background::default(),
            }],
            ..KeptDock::default()
        },
        ..DriveLook::default()
    };
    let desk = OneTerminal::default();
    *desk.drive.relock() = Some(drive.path().to_owned());
    *desk.look.relock() = pinned("To do.html");
    let link = Link::start(folder.path(), Relays::None, "Mac".to_owned(), desk.clone()).unwrap();
    let client = paired_phone(&link);
    let home = || loop {
        let told = told(&client);
        if told["type"] == "drive-look" {
            break told["widgets"]["pages"].clone();
        }
    };
    ask(&client, r#"{"type":"folders","folders":[]}"#);
    let cells = serde_json::json!({"x": 32, "y": 0, "width": 16, "height": 32, "page": 0});
    assert_eq!(
        home(),
        serde_json::json!([{"path": "/drive/To do.html", "cells": cells}])
    );
    *desk.look.relock() = pinned("Finances.html");
    assert_eq!(home()[0]["path"], "/drive/Finances.html");
}

/// A live page's query waits while another program writes its database, for seconds. The link
/// answers its other messages meanwhile: before, the one thread that answers them all waited
/// with the query, and so did the devices menu, which takes the same lock.
#[test]
fn a_live_page_s_request_that_waits_holds_up_none_of_the_link_s_other_answers() {
    use crate::sheets::sqlite::{Access, Connection};
    let folder = tempfile::tempdir().unwrap();
    let drive = tempfile::tempdir().unwrap();
    std::fs::write(drive.path().join("index.html"), "<p>Tasks</p>").unwrap();
    let writer = Connection::open(
        &drive.path().join("tasks.db"),
        Access::Creates,
        Duration::from_secs(60),
    )
    .unwrap();
    writer.run("CREATE TABLE tasks (title TEXT)").unwrap();
    writer.run("BEGIN EXCLUSIVE").unwrap();
    let desk = OneTerminal::default();
    *desk.live_page.relock() = Some(drive.path().join("index.html"));
    let link = Link::start(folder.path(), Relays::None, "Mac".to_owned(), desk).unwrap();
    let client = paired_phone(&link);
    ask(&client, r#"{"type":"live","file":"h1"}"#);
    let live = told(&client)["live"].as_str().unwrap().to_owned();
    let query = r#"{"file":"tasks.db","run":[["SELECT title FROM tasks",[]]]}"#;
    let url = format!(
        "nr://files/__nr/sql?q={}",
        query
            .bytes()
            .map(|byte| format!("%{byte:02X}"))
            .collect::<String>()
    );
    ask(
        &client,
        &format!(r#"{{"type":"fetch","live":"{live}","request":1,"url":"{url}"}}"#),
    );
    ask(&client, r#"{"type":"list"}"#);
    assert_eq!(
        told(&client)["type"],
        "folder",
        "the listing is answered while the query waits"
    );
    assert_eq!(link.devices().len(), 1, "and the devices are listed");
    let fetched = told(&client);
    assert_eq!(
        (fetched["type"].as_str(), fetched["request"].as_u64()),
        (Some("fetched"), Some(1))
    );
    drop(writer);
}

#[test]
fn a_device_without_the_code_is_turned_away_over_a_real_connection() {
    let folder = tempfile::tempdir().unwrap();
    let desk = OneTerminal::default();
    let link = Link::start(folder.path(), Relays::None, "Mac".to_owned(), desk.clone()).unwrap();
    let invite = Invite::parse(&link.invite().unwrap()).unwrap();

    let stranger = phone(&invite, Secret::generate());
    ask(
        &stranger,
        r#"{"type":"type","session":"s1","text":"rm -rf ~"}"#,
    );
    let refused = told(&stranger);
    assert_eq!(
        (refused["type"].as_str(), refused["why"].as_str()),
        (Some("refused"), Some("not-paired"))
    );
    assert_eq!(stranger.receive(WAIT), None);
    assert!(desk.typed.relock().is_empty());
    assert!(link.devices().is_empty());
}

#[test]
fn the_computer_has_a_name() {
    assert!(!computer_name().is_empty());
    assert!(!computer_name().contains('.'));
}

#[test]
fn the_settings_file_chooses_the_relay() {
    let settings = |text: &str| match serde_json::from_str(text).expect("JSON") {
        serde_json::Value::Object(settings) => settings,
        _ => panic!("settings are an object"),
    };
    assert_eq!(relays_of(&settings("{}")), Relays::Public);
    assert_eq!(
        relays_of(&settings(r#"{"phone_relay": 5}"#)),
        Relays::Public
    );
    assert_eq!(
        relays_of(&settings(r#"{"phone_relay": "none"}"#)),
        Relays::None
    );
    assert_eq!(
        relays_of(&settings(
            r#"{"phone_relay": " https://relay.example.com "}"#
        )),
        Relays::At("https://relay.example.com".to_owned())
    );
}

#[test]
fn a_written_file_takes_all_its_pieces_at_once_and_only_while_it_is_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Notes.md");
    std::fs::write(&path, "before").unwrap();
    let was = Stamp::of(&path).unwrap();
    let more = write_piece(&path, 1, 0, b"Hello ", None).unwrap();
    assert_eq!(more, Wrote::More);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before");
    // A piece that does not follow the last is refused, and nothing waits any more.
    assert!(write_piece(&path, 1, 9, b"there", None).is_err());
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);

    write_piece(&path, 1, 0, b"Hello ", None).unwrap();
    let ends = Some(Ends {
        was: Some(was),
        new: false,
    });
    let Wrote::Done(stamp) = write_piece(&path, 1, 6, b"there", ends).unwrap() else {
        panic!("the file took its pieces");
    };
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello there");
    assert_eq!(stamp.size, 11);
    // Told what the file was before that write, the next leaves it as it is.
    let kept = write_piece(&path, 1, 0, b"mine", ends).unwrap();
    assert_eq!(kept, Wrote::Kept(Stamp::of(&path).unwrap()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello there");
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    // A file that is gone is not made.
    let gone = folder.path().join("gone.md");
    assert!(write_piece(&gone, 1, 0, b"x", Some(Ends::default())).is_err());
    assert!(!gone.exists());
}

#[test]
fn a_file_two_devices_write_at_once_is_one_of_theirs_whole_and_one_written_twice_is_written() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Notes.md");
    std::fs::write(&path, "before").unwrap();
    let ends = |path: &Path| {
        Some(Ends {
            was: Stamp::of(path),
            new: false,
        })
    };
    let was = ends(&path);
    write_piece(&path, 1, 0, b"one, ", None).unwrap();
    write_piece(&path, 2, 0, b"TWO, ", None).unwrap();
    let wrote = write_piece(&path, 1, 5, b"whole", was).unwrap();
    assert!(matches!(wrote, Wrote::Done(_)));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one, whole");
    let late = write_piece(&path, 2, 5, b"WHOLE", was).unwrap();
    assert_eq!(late, Wrote::Kept(Stamp::of(&path).unwrap()));
    // The first did not hear that it was written, and says it all again on its next link.
    write_piece(&path, 3, 0, b"one, ", None).unwrap();
    let again = write_piece(&path, 3, 5, b"whole", was).unwrap();
    assert_eq!(again, Wrote::Done(Stamp::of(&path).unwrap()));
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}

/// Copying an old Mac file's resource fork moves its date, and the device's next save was then
/// taken for one of a file it did not know, and thrown away.
#[cfg(target_os = "macos")]
#[test]
fn a_file_with_a_resource_fork_is_saved_twice() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Notes.md");
    std::fs::write(&path, "before").unwrap();
    std::fs::write(path.join("..namedfork/rsrc"), vec![7; 100_000]).unwrap();
    let mut was = Stamp::of(&path);
    for text in ["one", "two"] {
        let ends = Some(Ends { was, new: false });
        let wrote = write_piece(&path, 1, 0, text.as_bytes(), ends).unwrap();
        let Wrote::Done(stamp) = wrote else {
            panic!("{text} was not written: {wrote:?}");
        };
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert_eq!(Some(stamp), Stamp::of(&path));
        was = Some(stamp);
    }
    let fork = std::fs::read(path.join("..namedfork/rsrc")).unwrap();
    assert_eq!(fork.len(), 100_000);
}

#[cfg(unix)]
#[test]
fn what_waits_to_be_a_private_file_is_private_too() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(".env");
    std::fs::write(&path, "before").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    // One left by a program that ended is not taken up, as anyone may read it.
    let at = waiting_path(&path, 1);
    std::fs::write(&at, "left").unwrap();
    std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o444)).unwrap();
    write_piece(&path, 1, 0, b"a secret", None).unwrap();
    let waiting = std::fs::metadata(&at).unwrap();
    assert_eq!(waiting.permissions().mode() & 0o777, 0o600);
}

/// The names of what waits can be worked out, so a folder from someone else could hold links by
/// them, and what a phone wrote to a file there went where they led.
#[cfg(unix)]
#[test]
fn what_waits_is_never_written_through_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let (path, theirs) = (folder.path().join("notes.txt"), folder.path().join("mine"));
    std::fs::write(&path, "before").unwrap();
    std::fs::write(&theirs, "not theirs").unwrap();
    let plant = || std::os::unix::fs::symlink(&theirs, waiting_path(&path, 1)).unwrap();
    let ends = Some(Ends {
        was: Stamp::of(&path),
        new: false,
    });
    plant();
    let wrote = write_piece(&path, 1, 0, b"after", ends).unwrap();
    assert!(matches!(wrote, Wrote::Done(_)));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "after");
    plant();
    assert!(write_piece(&path, 1, 10, b"more", None).is_err());
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "not theirs");
}

/// A program there writes to the file as soon as it is replaced. The device is told the stamp of
/// what it wrote itself, so that change is one it does not have.
#[test]
fn what_is_written_right_after_a_save_does_not_pass_for_the_save() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Notes.md");
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if std::fs::metadata(&path).is_ok_and(|details| details.len() == 5) {
                    std::fs::write(&path, "by the agent there").unwrap();
                }
            }
        });
        let ends = Some(Ends {
            was: None,
            new: false,
        });
        let sizes: Vec<_> = (0..300)
            .map(|_| {
                std::fs::write(&path, "before").unwrap();
                match write_piece(&path, 1, 0, b"saved", ends).unwrap() {
                    Wrote::Done(stamp) => stamp.size,
                    other => panic!("it was not written: {other:?}"),
                }
            })
            .collect();
        over.store(true, Ordering::Relaxed);
        assert!(sizes.iter().all(|size| *size == 5), "{sizes:?}");
    });
}

#[test]
fn reply_files_belong_to_the_drive_and_prefer_the_session_folder() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("drive");
    let work = root.join("Work");
    std::fs::create_dir_all(&work).unwrap();
    for folder in [temp.path(), &root, &work] {
        std::fs::write(folder.join("plan.md"), b"plan").unwrap();
    }
    let resolve = |path: &Path| super::resolve_in(&root, Some(&work), path);
    assert_eq!(
        resolve(Path::new("plan.md")).as_deref(),
        Some("Work/plan.md")
    );
    assert_eq!(
        resolve(&root.canonicalize().unwrap().join("plan.md")).as_deref(),
        Some("plan.md")
    );
    assert!(resolve(Path::new("../../plan.md")).is_none());
    assert!(resolve(&temp.path().join("plan.md")).is_none());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(temp.path().join("plan.md"), work.join("alias")).unwrap();
        assert!(resolve(Path::new("alias")).is_none());
    }
}

#[cfg(unix)]
#[test]
fn a_file_said_with_a_message_is_the_person_s_alone() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = bring_into(&folder.path().join("brought"), ".env", b"x").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"x");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let its = path.parent().unwrap();
    let modes = [mode(&path), mode(its), mode(its.parent().unwrap())];
    assert_eq!(modes, [0o600, 0o700, 0o700]);
}

#[test]
fn a_path_told_to_a_device_is_built_on_there_and_leads_back() {
    let folder = tempfile::tempdir().unwrap();
    // On Windows a whole path begins with `\\\\?\\`, and `/` is no separator in it.
    let root = folder.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("Films")).unwrap();
    std::fs::write(root.join("Films/Plan.md"), "plan").unwrap();
    let told = told_path(&root).unwrap();
    assert!(told.starts_with('/') && !told.contains('\\'), "{told}");
    let path = path_from_root(&format!("{told}/Films/Plan.md")).unwrap();
    assert_eq!(path, root.join("Films").join("Plan.md"));
    assert_eq!(std::fs::read(path).unwrap(), b"plan");
}
