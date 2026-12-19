use super::*;
use crate::remote::pages::{Drawn, Pages};
use crate::remote::protocol::{Item, Listing, Piece, Stamp, Wrote};
use crate::remote::screen::Run;
use crate::remote::service::Ends;
use crate::remote::tables::{Head, Row};
use crate::terminal::activity::Activity;
use northroom_link::{Address, Client};
use std::net::SocketAddr;

const WAIT: Duration = Duration::from_secs(10);

/// One terminal whose screen shows whatever was last typed into it.
#[derive(Clone, Default)]
pub(crate) struct OneTerminal {
    pub(crate) typed: Arc<Mutex<Vec<String>>>,
    /// The sizes it was fitted to, as "session columns x lines".
    pub(crate) fitted: Arc<Mutex<Vec<String>>>,
    /// The sessions it was asked to end.
    pub(crate) ended: Arc<Mutex<Vec<String>>>,
    /// The folders it was asked to start a session in; empty for the top of its drive.
    pub(crate) started_in: Arc<Mutex<Vec<String>>>,
    /// What its page holds once it was written, and how many times it was.
    pub(crate) page: Arc<Mutex<(Option<Vec<u8>>, u64)>>,
    /// The HTML file its "index.html" (`h1`) runs as a live page, when it has one.
    pub(crate) live_page: Arc<Mutex<Option<PathBuf>>>,
    following: Arc<Mutex<Vec<Sink>>>,
}

impl OneTerminal {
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
        }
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

    /// Only the page is written, whole in its one piece, while it is as the device says.
    fn write(&self, file: &str, from: u64, bytes: &[u8], ends: Option<Ends>) -> Option<Wrote> {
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

    fn follow(&self, _session: &str, _follower: u64, sink: Sink) -> bool {
        sink(b"state");
        self.following.relock().push(sink);
        true
    }

    fn unfollow(&self, _session: &str, _follower: u64) {
        self.following.relock().clear();
    }

    fn input(&self, _session: &str, bytes: &[u8]) {
        self.typed
            .relock()
            .push(String::from_utf8_lossy(bytes).into_owned());
    }

    fn start(&self, folder: Option<&str>) -> Option<String> {
        self.started_in
            .relock()
            .push(folder.unwrap_or_default().to_owned());
        None
    }

    fn keys(&self, _session: &str, text: &str) {
        self.typed.relock().push(text.to_owned());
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
        let whole = self.page();
        if file != "n1" || picture.is_some() {
            return None;
        }
        let rest = whole.get(from as usize..)?;
        Some(Piece {
            size: whole.len() as u64,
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
        if file != "h1" {
            return None;
        }
        self.live_page.relock().clone()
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
    Client::connect(secret, Relays::None, address).expect("the phone connects")
}

fn told(client: &Client) -> serde_json::Value {
    let bytes = client.receive(WAIT).expect("a message in time");
    serde_json::from_slice(&bytes).expect("JSON")
}

fn ask(client: &Client, message: &str) {
    client.send(message.as_bytes().to_vec());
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
    let more = write_piece(&path, 0, b"Hello ", None).unwrap();
    assert_eq!(more, Wrote::More);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before");
    // A piece that does not follow the last is refused, and nothing waits any more.
    assert!(write_piece(&path, 9, b"there", None).is_err());
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);

    write_piece(&path, 0, b"Hello ", None).unwrap();
    let ends = Some(Ends { was: Some(was) });
    let Wrote::Done(stamp) = write_piece(&path, 6, b"there", ends).unwrap() else {
        panic!("the file took its pieces");
    };
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello there");
    assert_eq!(stamp.size, 11);
    // Told what the file was before that write, the next leaves it as it is.
    let kept = write_piece(&path, 0, b"mine", ends).unwrap();
    assert_eq!(kept, Wrote::Kept(Stamp::of(&path).unwrap()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello there");
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    // A file that is gone is not made.
    let gone = folder.path().join("gone.md");
    assert!(write_piece(&gone, 0, b"x", Some(Ends { was: None })).is_err());
    assert!(!gone.exists());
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
