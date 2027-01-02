use super::*;
use crate::columns::Columns;
use crate::remote::devices::FILE;
use crate::remote::pages::{Drawn, Pages};
use crate::remote::protocol::{Item, Piece, Stamp, Wrote};
use crate::remote::service::Ends;
use crate::remote::tables::Shown;
use crate::sessions::history::Call;
use crate::terminal::activity::Activity;
use crate::terminal::input::Key as Pressable;
use crate::Relock;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PHONE: Key = [1; 32];
const STRANGER: Key = [2; 32];

/// Terminals that record what was done to them.
#[derive(Default)]
struct FakeDesk {
    running: RefCell<Vec<Running>>,
    /// The text each running session's screen shows.
    shows: RefCell<HashMap<String, String>>,
    done: RefCell<Vec<String>>,
    /// Who follows which session's output.
    followed: RefCell<Vec<(String, u64, Sink)>>,
    /// The HTML files a device may run as live pages, by id.
    pages: RefCell<HashMap<String, PathBuf>>,
    /// The skin's look, when the desk has one to tell.
    look: RefCell<Option<crate::remote::protocol::Looks>>,
    /// The pages (Markdown) a device may type in, by id.
    page_files: RefCell<HashMap<String, PathBuf>>,
    /// What was said in every session, and in which conversation, where that is not `said_parts`.
    said: RefCell<Option<(String, Vec<Part>)>>,
    /// The voice of every session's agent.
    voice: RefCell<Voice>,
    /// The first part that may have more words yet, where that is not the last.
    grows_from: Cell<Option<usize>>,
    /// Every session has a full-screen program on its screen.
    full_screen: Cell<bool>,
    /// The drive as the window shows it, when a device may look at it.
    window: RefCell<Option<Columns>>,
}

impl FakeDesk {
    /// `session` writes `bytes`, as its followers hear it.
    fn writes(&self, session: &str, bytes: &[u8]) {
        for (followed, _, sink) in self.followed.borrow().iter() {
            if followed == session {
                sink(bytes);
            }
        }
    }

    fn with(sessions: &[(&str, Activity)]) -> Self {
        let desk = Self::default();
        for (id, activity) in sessions {
            desk.running.borrow_mut().push(Running {
                id: (*id).to_owned(),
                name: format!("{id} name"),
                folder: "Work".to_owned(),
                doing: String::new(),
                agent: "Claude Code".to_owned(),
                question: String::new(),
                activity: *activity,
            });
            desk.shows
                .borrow_mut()
                .insert((*id).to_owned(), format!("{id} screen"));
        }
        desk
    }

    fn done(&self) -> Vec<String> {
        self.done.borrow().clone()
    }
}

fn screen_showing(text: &str) -> Screen {
    Screen {
        columns: 40,
        lines: 10,
        ink: "#ffffff".to_owned(),
        ground: "#000000".to_owned(),
        rows: vec![vec![crate::remote::screen::Run {
            text: text.to_owned(),
            ..Default::default()
        }]],
        cursor: None,
    }
}

/// What was said in every session a `FakeDesk` runs.
fn said_parts() -> Vec<Part> {
    vec![
        Part::You {
            text: "Sort them".to_owned(),
            pictures: Vec::new(),
        },
        Part::Did {
            steps: vec!["Read money.db".to_owned()],
        },
        Part::Said {
            text: "Sorted 41.".to_owned(),
        },
    ]
}

impl Desk for FakeDesk {
    fn show_folders(&self, _link: u64, _folders: Vec<String>, _sink: ViewSink) -> bool {
        self.window.borrow().is_some()
    }

    fn drive_look(&self) -> Option<DriveLook> {
        self.window.borrow().as_ref().map(Columns::look)
    }

    fn set_drive_look(&self, look: DriveLook) -> bool {
        let mut window = self.window.borrow_mut();
        window
            .as_mut()
            .map(|window| window.take_look(look))
            .is_some()
    }

    fn look(&self) -> Option<Arc<crate::remote::protocol::Looks>> {
        self.look.borrow().clone().map(Arc::new)
    }

    /// The theme has one piece of art.
    fn art(&self, name: &str, from: u64, length: usize) -> Option<Piece> {
        (name == "day").then(|| crate::remote::run::piece_of(b"a painting", from, length))
    }

    fn live(&self, file: &str) -> Option<PathBuf> {
        self.pages.borrow().get(file).cloned()
    }

    fn page_path(&self, file: &str) -> Option<PathBuf> {
        self.page_files.borrow().get(file).cloned()
    }

    fn source(&self, file: &str) -> Option<Stamp> {
        (file == "logo").then_some(Stamp {
            size: 120,
            changed: 1_700_000_000_000,
        })
    }

    fn write_page(&self, file: &str, text: &str) -> bool {
        let path = self.page_files.borrow().get(file).cloned();
        self.done.borrow_mut().push(format!("write page {file}"));
        path.is_some_and(|path| std::fs::write(path, text).is_ok())
    }

    fn import(&self, name: &str, bytes: &[u8]) -> Option<String> {
        let text = std::str::from_utf8(bytes).ok()?;
        self.done.borrow_mut().push(format!("import {name} {text}"));
        Some("id".into())
    }

    fn bring(&self, name: &str, _bytes: &[u8]) -> Option<String> {
        Some(format!("/brought/{name}"))
    }

    fn sessions(&self) -> Vec<Running> {
        self.running.borrow().clone()
    }

    /// Takes an answer to the offer named `shown` alone.
    fn answer(&self, session: &str, token: &str, given: &Given) -> bool {
        let taken = token == "shown";
        if taken {
            self.done
                .borrow_mut()
                .push(format!("answer {session} {given:?}"));
        }
        taken
    }

    fn history(&self, session: &str, window: Which) -> Option<Said> {
        self.shows.borrow().get(session)?;
        let said = self.said.borrow().clone();
        let (conversation, all) = said.unwrap_or_else(|| ("c1".to_owned(), said_parts()));
        let (from, parts) = crate::sessions::history::windowed(&all, window);
        Some(Said {
            conversation,
            from,
            total: all.len(),
            parts: parts.to_vec(),
            grows_from: self.grows_from.get().unwrap_or(all.len().saturating_sub(1)),
            voice: self.voice.borrow().clone(),
        })
    }

    /// Orders the bridge of the conversation `c1` alone.
    fn order(&self, session: &str, conversation: &str, line: &str) -> bool {
        let order = Order::read(line).filter(|_| conversation == "c1");
        let done = order.map(|order| format!("order {session} {order:?}"));
        self.done.borrow_mut().extend(done.clone());
        done.is_some()
    }

    fn start(&self, folder: Option<&str>, _command: Option<&str>) -> Option<String> {
        let id = format!("s{}", self.running.borrow().len() + 1);
        self.running.borrow_mut().push(Running {
            id: id.clone(),
            name: "Terminal".to_owned(),
            folder: folder.unwrap_or("Work").to_owned(),
            doing: String::new(),
            agent: String::new(),
            question: String::new(),
            activity: Activity::Idle,
        });
        Some(id)
    }

    fn screen(&self, session: &str) -> Option<Screen> {
        self.shows
            .borrow()
            .get(session)
            .map(|text| screen_showing(text))
    }

    fn fit(&self, session: &str, grid: Option<GridSize>) {
        let size = grid.map_or("own size".to_owned(), |grid| {
            format!("{}x{}", grid.columns, grid.lines)
        });
        self.done.borrow_mut().push(format!("fit {session} {size}"));
    }

    fn paste(&self, session: &str, text: &str) {
        self.done
            .borrow_mut()
            .push(format!("paste {session} {text}"));
    }

    fn keys(&self, session: &str, text: &str) {
        self.done
            .borrow_mut()
            .push(format!("keys {session} {text}"));
    }

    /// The page `p1` holds "hello, phone", and picture 0 of the document `d1` holds "png".
    fn read(&self, file: &str, picture: Option<usize>, from: u64, length: usize) -> Option<Piece> {
        let held: &[u8] = match (file, picture) {
            ("p1", None) => b"hello, phone",
            ("d1", Some(0)) => b"png",
            _ => return None,
        };
        let start = usize::try_from(from).ok()?.min(held.len());
        let end = start.saturating_add(length).min(held.len());
        Some(Piece {
            size: held.len() as u64,
            changed: None,
            bytes: held[start..end].to_vec(),
        })
    }

    /// The table `t1` has one sheet of two columns and 500 rows.
    fn table(&self, file: &str) -> Option<Vec<Head>> {
        (file == "t1").then(|| {
            vec![Head {
                name: "Prices".to_owned(),
                columns: vec!["A".to_owned(), "B".to_owned()],
                widths: vec![120.0, 56.0],
                rows: 500,
                charts: Vec::new(),
            }]
        })
    }

    /// Each cell of `t1` and of `wide` holds its row's number.
    fn rows(&self, file: &str, _sheet: usize, from: usize, count: usize) -> Option<Vec<Row>> {
        let columns = match file {
            "t1" => 1,
            "wide" => 2000,
            _ => return None,
        };
        let row = |row: usize| {
            let cell = Some(Shown {
                text: row.to_string(),
                align: Some("end"),
                bold: false,
            });
            vec![cell; columns]
        };
        Some((from..(from + count).min(500)).map(row).collect())
    }

    /// The document `d1` has two pages.
    fn pages(&self, file: &str) -> Option<Pages> {
        (file == "d1").then_some(Pages {
            width: 612.0,
            height: 792.0,
            count: 2,
        })
    }

    /// Each page of `d1` draws one picture as wide as the page.
    fn marks(&self, file: &str, _page: usize, width: f64) -> Option<Vec<Drawn>> {
        (file == "d1").then(|| {
            vec![Drawn::Picture {
                frame: [0.0, 0.0, width, width],
                picture: 0,
                crop: [0.0; 4],
            }]
        })
    }

    /// The top of the drive holds one folder, `f1`, which holds one page.
    fn folder(&self, folder: Option<&str>) -> Option<Listing> {
        let item = |id: &str, name: &str, kind, size| Item {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            size,
            extension: None,
            changed: None,
        };
        match folder {
            None => Some(Listing {
                name: "Drive".to_owned(),
                items: vec![item("f1", "Work", "folder", None)],
            }),
            Some("f1") => Some(Listing {
                name: "Work".to_owned(),
                items: vec![item("p1", "Notes", "page", Some(12))],
            }),
            Some(_) => None,
        }
    }

    fn press(&self, session: &str, pressed: Pressed) {
        self.done
            .borrow_mut()
            .push(format!("press {session} {pressed:?}"));
    }

    fn scroll(&self, session: &str, lines: i32) {
        self.done
            .borrow_mut()
            .push(format!("scroll {session} {lines}"));
    }

    /// A running session's state is its screen's text, and that there was more before it.
    fn follow(&self, session: &str, follower: u64, extent: Extent, sink: Sink) -> bool {
        let Some(shown) = self.shows.borrow().get(session).cloned() else {
            return false;
        };
        let shown = match extent {
            Extent::Screen => shown,
            Extent::Whole => format!("{shown} and before"),
        };
        sink(shown.as_bytes());
        let mut followed = self.followed.borrow_mut();
        followed.retain(|(followed, by, _)| !(followed == session && *by == follower));
        followed.push((session.to_owned(), follower, sink));
        true
    }

    fn is_full_screen(&self, _: &str) -> bool {
        self.full_screen.get()
    }

    fn unfollow(&self, session: &str, follower: u64) {
        self.followed
            .borrow_mut()
            .retain(|(followed, by, _)| !(followed == session && *by == follower));
        self.done
            .borrow_mut()
            .push(format!("unfollow {session} {follower}"));
    }

    fn input(&self, session: &str, bytes: &[u8]) {
        self.done
            .borrow_mut()
            .push(format!("input {session} {bytes:?}"));
    }

    fn end(&self, session: &str) {
        self.running.borrow_mut().retain(|one| one.id != session);
        self.shows.borrow_mut().remove(session);
        self.done.borrow_mut().push(format!("end {session}"));
    }

    /// "locked" takes nothing; any other file's stamp says how much the last piece ended at.
    /// Page 0 of `d1` has one check box.
    fn fields(&self, file: &str, page: usize, width: f64) -> Vec<Field> {
        if file != "d1" || page != 0 {
            return Vec::new();
        }
        vec![Field {
            field: 0,
            frame: [10.0, 20.0, width / 10.0, 12.0],
            text: None,
            checked: Some(false),
            size: None,
        }]
    }

    /// The table `t1` takes typing in its first column; a formula works out its second.
    fn cell(&self, file: &str, at: CellAt) -> Result<String, Why> {
        match (file, at.column) {
            ("t1", 0) => Ok(format!("row {}", at.row)),
            ("t1", 1) => Err(Why::FormulaCell),
            _ => Err(Why::Value),
        }
    }

    fn run(&self, file: &str, run: &Origin) -> Option<String> {
        (file == "d1").then(|| format!("{} at {}", run.part, run.at.start))
    }

    fn held(&self, file: &str) -> Option<(String, bool)> {
        (file == "s1").then(|| ("Title: Blue Monday\n".to_owned(), true))
    }

    /// Every file takes a change but one that asks for the text `no`.
    fn change(&self, file: &str, change: &Change) -> Result<(), Why> {
        if matches!(change, Change::Held { text } if text == "no") {
            return Err(Why::NoRoom);
        }
        self.done
            .borrow_mut()
            .push(format!("change {file} {change:?}"));
        Ok(())
    }

    fn write(
        &self,
        _link: u64,
        file: &str,
        from: u64,
        bytes: &[u8],
        ends: Option<Ends>,
    ) -> Option<Wrote> {
        if file == "locked" {
            return None;
        }
        let Some(ends) = ends else {
            let text = String::from_utf8_lossy(bytes);
            self.done
                .borrow_mut()
                .push(format!("write {file} at {from}: {text}"));
            return Some(Wrote::More);
        };
        // It is 3 bytes written at 5, to a device that says what it was.
        let now = Stamp {
            size: 3,
            changed: 5,
        };
        if ends.was.is_some_and(|was| was != now) {
            return Some(Wrote::Kept(now));
        }
        let text = String::from_utf8_lossy(bytes);
        self.done
            .borrow_mut()
            .push(format!("write {file} at {from}: {text}"));
        Some(Wrote::Done(Stamp {
            size: from + bytes.len() as u64,
            changed: 7,
        }))
    }
}

struct Fixture {
    service: Service,
    desk: FakeDesk,
    now: Instant,
    _folder: tempfile::TempDir,
}

fn fixture(sessions: &[(&str, Activity)]) -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let devices = Devices::open(&folder.path().join(FILE), || [7; 32]);
    Fixture {
        service: Service::new("Mac".to_owned(), devices, true),
        desk: FakeDesk::with(sessions),
        now: Instant::now(),
        _folder: folder,
    }
}

fn pair_message(code: &str, name: &str) -> String {
    format!(r#"{{"type":"pair","code":"{code}","name":"{name}"}}"#)
}

const WATCH_S1: &str = r#"{"type":"watch","session":"s1","columns":48,"lines":30}"#;

impl Fixture {
    /// What the service answers `message` from `link` with, a live page's request answered as
    /// the link's fetchers answer it (`run`).
    fn ask(&mut self, link: u64, message: &str) -> Vec<Out> {
        let out = self
            .service
            .message(link, message.as_bytes(), &self.desk, self.now);
        out.into_iter()
            .map(|out| match out {
                Out::Fetch(link, fetch) => Out::Tell(link, fetch.answer()),
                other => other,
            })
            .collect()
    }

    /// Connects `PHONE` on `link` already paired and greeted.
    fn paired(&mut self, link: u64) {
        let code = self.service.offer(self.now);
        self.service.opened(link, PHONE);
        self.ask(link, &pair_message(&code, "Phone"));
        self.ask(link, r#"{"type":"hello"}"#);
    }
}

fn welcome() -> Tell {
    Tell::Welcome {
        host: "Mac".to_owned(),
        version: env!("CARGO_PKG_VERSION"),
        can: crate::remote::protocol::CAN,
        home: None,
    }
}

/// What a followed session's output was carried to each device as: (link, session, bytes).
type Carried = Arc<Mutex<Vec<(u64, String, Vec<u8>)>>>;

impl Fixture {
    /// Keeps what the service carries outside its answers.
    fn carried(&mut self) -> Carried {
        self.carried_slowly(&Arc::default())
    }

    /// As `carried`, by a link on which `waits` bytes wait.
    fn carried_slowly(&mut self, waits: &Arc<AtomicUsize>) -> Carried {
        let waits = Arc::clone(waits);
        let carried = Carried::default();
        let keeping = Arc::clone(&carried);
        let carry: Carry = Arc::new(move |link, tell| {
            if let Tell::Output { session, data } = tell {
                let bytes = crate::remote::bytes::read(&data).expect("output is base64");
                keeping.relock().push((link, session, bytes));
            }
        });
        let waits = Arc::new(move |_| {
            let waits = waits.load(Ordering::Relaxed);
            Waiting {
                live: waits,
                output: waits,
                late: false,
            }
        });
        self.service.carried_by(carry, waits, Arc::new(|_| {}));
        carried
    }

    /// As `carried`, by a link that has a lane for output, where what was carried waits until
    /// the test takes it and is `late` when the test says so.
    fn carried_late(&mut self, late: &Arc<AtomicBool>) -> Carried {
        let carried = self.carried();
        let (carry, late) = (Arc::clone(&self.service.carry), Arc::clone(late));
        let (waiting, skipped) = (Arc::clone(&carried), Arc::clone(&carried));
        let waits = Arc::new(move |_| Waiting {
            live: 0,
            output: waiting
                .relock()
                .iter()
                .map(|(_, _, bytes)| bytes.len())
                .sum(),
            late: late.load(Ordering::Relaxed),
        });
        let skip = Arc::new(move |_| skipped.relock().clear());
        self.service.carried_by(carry, waits, skip);
        carried
    }
}

/// Takes what was `carried`, each as its session and its words, those of over 99 bytes as how
/// many there are.
fn taken(carried: &Carried) -> Vec<String> {
    let carried = std::mem::take(&mut *carried.relock());
    let words = |bytes: Vec<u8>| match bytes.len() {
        0..=99 => String::from_utf8(bytes).unwrap(),
        many => format!("{many} bytes"),
    };
    carried
        .into_iter()
        .map(|(_, _, bytes)| words(bytes))
        .collect()
}

/// A program that wrote much and stopped was shown from its first line to its last, for as long
/// as a slow link took to carry them.
#[test]
fn output_that_waited_too_long_is_left_out_and_the_screen_as_it_is_goes_in_its_place() {
    let mut fixture = fixture(&[("s1", Activity::Working), ("s2", Activity::Idle)]);
    let late = Arc::<AtomicBool>::default();
    let carried = fixture.carried_late(&late);
    fixture.paired(1);
    fixture.ask(1, FOLLOW_S1);
    fixture.ask(1, &FOLLOW_S1.replace("s1", "s2"));
    assert_eq!(taken(&carried), ["s1 screen", "s2 screen"]);
    let now = Instant::now();
    fixture.service.catch_up(1, &fixture.desk, now);

    // Little that is late is only a link that stood still for a moment: it goes as it was.
    late.store(true, Ordering::Relaxed);
    fixture.desk.writes("s1", b"a line");
    fixture.service.catch_up(1, &fixture.desk, now);
    assert_eq!(taken(&carried), ["a line"]);
    fixture.service.catch_up(1, &fixture.desk, now);

    // Much of it is not sent, and only who wrote is given afresh.
    fixture
        .desk
        .writes("s1", &vec![b'x'; BACKLOG_LEFT_BYTES + 1]);
    fixture.service.catch_up(1, &fixture.desk, now);
    assert_eq!(taken(&carried), ["s1 screen"]);
    fixture.desk.writes("s1", b"after");
    assert_eq!(taken(&carried), ["after"]);
}

#[test]
fn a_scrollback_comes_once_the_link_keeps_up_and_nothing_is_typed_and_makes_way_for_a_key() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    let long = "long ".repeat(BACKLOG_LEFT_BYTES);
    let before = Arc::new(AtomicBool::new(true));
    let carried = fixture.carried_late(&before);
    fixture.paired(1);
    fixture.ask(1, FOLLOW_S1);
    assert_eq!(taken(&carried), ["s1 screen"]);
    let start = Instant::now();
    let look = |fixture: &mut Fixture, seconds: f64| {
        let now = start + KEPT_UP_FOR.mul_f64(seconds);
        fixture.service.catch_up(1, &fixture.desk, now);
    };
    look(&mut fixture, 0.0);
    look(&mut fixture, 0.9);
    // A key starts the wait again.
    fixture.ask(1, TYPE_S1);
    look(&mut fixture, 1.0);
    look(&mut fixture, 1.9);
    assert_eq!(taken(&carried), Vec::<String>::new());
    let shown = fixture
        .desk
        .shows
        .borrow_mut()
        .insert("s1".to_owned(), long);
    look(&mut fixture, 2.0);
    let whole = carried.relock().len();
    assert!(whole > 1);

    // A program that goes on while it is on its way does not have it sent again without end.
    fixture.desk.writes("s1", b"a line");
    look(&mut fixture, 2.1);
    assert_eq!(carried.relock().len(), whole + 1);

    // What is typed is not to show behind all of it.
    fixture
        .desk
        .shows
        .borrow_mut()
        .insert("s1".to_owned(), shown.unwrap());
    fixture.ask(1, TYPE_S1);
    look(&mut fixture, 2.2);
    assert_eq!(taken(&carried), ["s1 screen"]);

    // Taken back, it comes after twice as long, and once.
    look(&mut fixture, 3.0);
    look(&mut fixture, 4.9);
    assert_eq!(taken(&carried), Vec::<String>::new());
    look(&mut fixture, 5.0);
    assert_eq!(taken(&carried), ["s1 screen and before"]);
    look(&mut fixture, 6.0);
    look(&mut fixture, 20.0);
    assert_eq!(taken(&carried), Vec::<String>::new());
    assert_eq!(fixture.service.links[&1].taken_back, 0);
}

/// The scrollback was asked for while vim was on the screen, whose state has none, and never
/// again: with vim gone, another computer showed nothing above the prompt.
#[test]
fn a_scrollback_waits_for_a_full_screen_program_to_end() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    let carried = fixture.carried_late(&Arc::default());
    fixture.paired(1);
    fixture.ask(1, FOLLOW_S1);
    assert_eq!(taken(&carried), ["s1 screen"]);
    let start = Instant::now();
    let look = |fixture: &mut Fixture, seconds: f64| {
        let now = start + KEPT_UP_FOR.mul_f64(seconds);
        fixture.service.catch_up(1, &fixture.desk, now);
    };
    fixture.desk.full_screen.set(true);
    look(&mut fixture, 0.0);
    look(&mut fixture, 9.0);
    assert_eq!(taken(&carried), Vec::<String>::new());
    fixture.desk.full_screen.set(false);
    look(&mut fixture, 9.1);
    assert_eq!(taken(&carried), ["s1 screen and before"]);
}

#[test]
fn a_session_that_writes_while_late_output_is_taken_back_is_given_afresh_too() {
    let mut fixture = fixture(&[("s1", Activity::Working), ("s2", Activity::Idle)]);
    let carried = fixture.carried_late(&Arc::new(AtomicBool::new(true)));
    fixture.paired(1);
    fixture.ask(1, FOLLOW_S1);
    fixture.ask(1, &FOLLOW_S1.replace("s1", "s2"));
    fixture
        .desk
        .writes("s1", &vec![b'x'; BACKLOG_LEFT_BYTES + 1]);
    // Neither state waits any more, as the look finds before s2 writes.
    let linked = fixture.service.links.get_mut(&1).unwrap();
    linked.flows["s2"].waits.store(false, Ordering::SeqCst);
    let desk = &fixture.desk;
    let waits = || {
        desk.writes("s2", b"meanwhile");
        Waiting {
            output: 1,
            late: true,
            live: 0,
        }
    };
    let now = Instant::now();
    linked.skip_late(waits, || carried.relock().clear(), now);
    let mut given = linked.to_be_given(now);
    given.sort_by(|(one, _), (other, _)| one.cmp(other));
    let screen = |session: &str| (session.to_owned(), Extent::Screen);
    assert_eq!(given, [screen("s1"), screen("s2")]);
}

#[test]
fn a_session_that_writes_faster_than_the_link_carries_is_given_as_it_is_once_there_is_room() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    let waits = Arc::<AtomicUsize>::default();
    let carried = fixture.carried_slowly(&waits);
    fixture.paired(1);
    fixture.ask(1, FOLLOW_S1);
    let words = |carried: &Carried| -> Vec<String> {
        let carried = std::mem::take(&mut *carried.relock());
        let text = |(_, _, bytes)| String::from_utf8(bytes).unwrap();
        carried.into_iter().map(text).collect()
    };
    fixture.desk.writes("s1", b"line 1");
    waits.store(BACKLOG_MOST_BYTES + 1, Ordering::Relaxed);
    fixture.desk.writes("s1", b"line 2");
    fixture.desk.writes("s1", b"line 3");
    assert_eq!(words(&carried), ["s1 screen", "line 1", "line 2"]);
    // Still on its way: nothing more is put behind it.
    fixture.service.changes(&fixture.desk);
    fixture.desk.writes("s1", b"line 4");
    assert_eq!(words(&carried), Vec::<String>::new());

    waits.store(0, Ordering::Relaxed);
    fixture.service.changes(&fixture.desk);
    fixture.desk.writes("s1", b"line 5");
    assert_eq!(words(&carried), ["s1 screen", "line 5"]);
    fixture.service.changes(&fixture.desk);
    assert_eq!(words(&carried), Vec::<String>::new(), "once");
}

const FOLLOW_S1: &str = r#"{"type":"follow","session":"s1","columns":120,"lines":40}"#;
const TYPE_S1: &str = r#"{"type":"input","session":"s1","data":"bA=="}"#;

#[test]
fn a_followed_session_sends_its_state_then_its_output_and_takes_raw_input() {
    let mut fixture = fixture(&[("s1", Activity::Working), ("s2", Activity::Idle)]);
    let carried = fixture.carried();
    fixture.paired(1);
    assert_eq!(fixture.ask(1, FOLLOW_S1), []);
    fixture.desk.writes("s1", b"\x1b[31mred");
    // Another session's output is not this device's to hear.
    fixture.desk.writes("s2", b"elsewhere");
    assert_eq!(
        *carried.relock(),
        [
            (1, "s1".to_owned(), b"s1 screen".to_vec()),
            (1, "s1".to_owned(), b"\x1b[31mred".to_vec()),
        ]
    );
    // Typed bytes arrive as they are, an escape sequence included; the view's size follows.
    let typed = crate::remote::bytes::written(b"\x1b[A\r");
    fixture.ask(
        1,
        &format!(r#"{{"type":"input","session":"s1","data":"{typed}"}}"#),
    );
    fixture.ask(
        1,
        r#"{"type":"fit","session":"s1","columns":80,"lines":24}"#,
    );
    // A session the device does not follow is not fitted to it.
    fixture.ask(
        1,
        r#"{"type":"fit","session":"s2","columns":80,"lines":24}"#,
    );
    assert_eq!(
        fixture.desk.done(),
        ["fit s1 120x40", "input s1 [27, 91, 65, 13]", "fit s1 80x24"]
    );
}

#[test]
fn a_device_follows_several_sessions_and_each_is_let_go_alone_or_with_the_link() {
    let mut fixture = fixture(&[("s1", Activity::Working), ("s2", Activity::Idle)]);
    let carried = fixture.carried();
    fixture.paired(1);
    fixture.ask(1, FOLLOW_S1);
    fixture.ask(
        1,
        r#"{"type":"follow","session":"s2","columns":90,"lines":30}"#,
    );
    fixture.ask(1, r#"{"type":"unfollow","session":"s1"}"#);
    fixture.desk.writes("s1", b"unheard");
    fixture.desk.writes("s2", b"heard");
    assert_eq!(
        carried.relock().last().map(|last| last.2.clone()),
        Some(b"heard".to_vec())
    );
    assert_eq!(
        carried.relock().len(),
        3,
        "two states and one piece of output"
    );
    fixture.service.closed(1, &fixture.desk);
    assert_eq!(
        fixture.desk.done(),
        [
            "fit s1 120x40",
            "fit s2 90x30",
            "unfollow s1 1",
            "fit s1 own size",
            "unfollow s2 1",
            "fit s2 own size",
        ]
    );
}

#[test]
fn a_followed_session_that_is_not_running_or_ends_is_reported_gone() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    let gone = |session: &str| {
        vec![Out::Tell(
            1,
            Tell::Gone {
                session: session.to_owned(),
            },
        )]
    };
    assert_eq!(
        fixture.ask(
            1,
            r#"{"type":"follow","session":"none","columns":80,"lines":24}"#
        ),
        gone("none")
    );
    fixture.ask(1, FOLLOW_S1);
    fixture.desk.running.borrow_mut().clear();
    fixture.desk.shows.borrow_mut().clear();
    let changes = fixture.service.changes(&fixture.desk);
    assert!(changes.ends_with(&gone("s1")), "{changes:?}");
    // Told once: it is no longer followed.
    assert_eq!(fixture.service.changes(&fixture.desk), []);
}

#[test]
fn a_stranger_is_refused_and_touches_nothing() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.service.opened(1, STRANGER);
    for message in [
        r#"{"type":"hello"}"#,
        r#"{"type":"type","session":"s1","text":"rm -rf ~"}"#,
        WATCH_S1,
    ] {
        assert_eq!(fixture.ask(1, message), refused(1, Refusal::NotPaired));
    }
    assert!(fixture.desk.done().is_empty());
}

#[test]
fn the_code_on_screen_pairs_a_phone_once() {
    let mut fixture = fixture(&[]);
    let code = fixture.service.offer(fixture.now);
    let pair = pair_message(&code, "Tanner's phone");
    fixture.service.opened(1, PHONE);
    assert_eq!(fixture.service.offer_left(fixture.now), 1.0);
    assert_eq!(fixture.ask(1, &pair), [Out::Tell(1, welcome())]);
    assert!(fixture.service.devices().is_paired(&PHONE));
    // The code is used up, which is what closes the dialog that showed it.
    assert_eq!(fixture.service.offer_left(fixture.now), 0.0);
    assert_eq!(fixture.service.devices().list()[0].name, "Tanner's phone");

    // The same code, read off the screen by someone else, no longer works.
    fixture.service.opened(2, STRANGER);
    assert_eq!(fixture.ask(2, &pair), refused(2, Refusal::WrongCode));
    assert!(!fixture.service.devices().is_paired(&STRANGER));
}

#[test]
fn a_wrong_old_or_withdrawn_code_pairs_nobody() {
    let mut fixture = fixture(&[]);
    fixture.service.opened(1, STRANGER);
    let guess = pair_message("guess", "x");
    assert_eq!(fixture.ask(1, &guess), refused(1, Refusal::WrongCode));

    let code = fixture.service.offer(fixture.now);
    fixture.now += crate::remote::pairing::OFFER_LASTS + Duration::from_secs(1);
    let late = pair_message(&code, "x");
    assert_eq!(fixture.ask(1, &late), refused(1, Refusal::WrongCode));

    let code = fixture.service.offer(fixture.now);
    fixture.service.withdraw_offer();
    let withdrawn = pair_message(&code, "x");
    assert_eq!(fixture.ask(1, &withdrawn), refused(1, Refusal::WrongCode));
    assert!(fixture.service.devices().list().is_empty());
}

fn looks(accent: &str) -> crate::remote::protocol::Looks {
    let look = crate::remote::protocol::Look {
        accent: accent.to_owned(),
        needs_you: accent.to_owned(),
        finished: "#c9a0b0".to_owned(),
        working: "#eeeef0".to_owned(),
        idle: "#9e9ea0".to_owned(),
        dress: None,
    };
    crate::remote::protocol::Looks {
        light: look.clone(),
        dark: look,
        mode: None,
        moves: true,
        shader: None,
    }
}

#[test]
fn a_paired_phone_is_told_the_skin_s_look_with_its_sessions_and_again_when_it_changes() {
    let mut fixture = fixture(&[("idle", Activity::Idle)]);
    *fixture.desk.look.borrow_mut() = Some(looks("#ff8fb1"));
    let code = fixture.service.offer(fixture.now);
    fixture.service.opened(1, PHONE);
    fixture.ask(1, &pair_message(&code, "Phone"));
    let out = fixture.ask(1, r#"{"type":"hello"}"#);
    let told = |out: &[Out]| {
        out.iter()
            .filter_map(|out| match out {
                Out::Tell(1, Tell::Look { dark, .. }) => Some(dark.accent.clone()),
                _ => None,
            })
            .collect::<Vec<String>>()
    };
    assert_eq!(told(&out), ["#ff8fb1"]);
    let look_at = out
        .iter()
        .position(|out| matches!(out, Out::Tell(1, Tell::Look { .. })));
    let sessions_at = out
        .iter()
        .position(|out| matches!(out, Out::Tell(1, Tell::Sessions { .. })));
    assert!(
        look_at < sessions_at,
        "the look comes before the sessions it colours"
    );
    assert!(
        told(&fixture.service.changes(&fixture.desk)).is_empty(),
        "told once"
    );
    *fixture.desk.look.borrow_mut() = Some(looks("#3ee6ff"));
    assert_eq!(told(&fixture.service.changes(&fixture.desk)), ["#3ee6ff"]);
    let json = serde_json::to_value(Tell::Look {
        light: Box::new(looks("#000000").light),
        dark: Box::new(looks("#ffffff").dark),
        mode: None,
        moves: true,
        shader: None,
    })
    .expect("json");
    assert_eq!(json["type"], "look");
    assert_eq!(json["dark"]["needsYou"], "#ffffff");
    // A phone from before the whole theme finds what it knew, and the rest is not said.
    assert_eq!(json["dark"].as_object().expect("a look").len(), 5);
    assert_eq!(json["moves"], true);
    assert!(json.get("mode").is_none() && json.get("shader").is_none());
}

#[test]
fn a_paired_phone_is_sent_the_art_its_look_names_a_piece_at_a_time() {
    let mut fixture = fixture(&[]);
    let asked = r#"{"type":"art","name":"day","from":2,"length":5}"#;
    fixture.service.opened(2, [9; 32]);
    assert_eq!(fixture.ask(2, asked), refused(2, Refusal::NotPaired));
    fixture.paired(1);
    assert_eq!(
        fixture.ask(1, asked),
        [Out::Tell(
            1,
            Tell::Art {
                name: "day".to_owned(),
                from: 2,
                size: 10,
                data: crate::remote::bytes::written(b"paint"),
            }
        )]
    );
    let gone = r#"{"type":"art","name":"night","length":5}"#;
    assert_eq!(
        fixture.ask(1, gone),
        [Out::Tell(
            1,
            Tell::NoArt {
                name: "night".to_owned()
            }
        )]
    );
}

#[test]
fn a_paired_phone_is_greeted_with_the_sessions_most_urgent_first() {
    let mut fixture = fixture(&[("idle", Activity::Idle), ("waiting", Activity::NeedsYou)]);
    let code = fixture.service.offer(fixture.now);
    fixture.service.opened(1, PHONE);
    fixture.ask(1, &pair_message(&code, "Phone"));
    let out = fixture.ask(1, r#"{"type":"hello"}"#);
    assert_eq!(out[0], Out::Tell(1, welcome()));
    let Out::Tell(1, Tell::Sessions { sessions }) = &out[1] else {
        panic!("the sessions follow the welcome");
    };
    let order: Vec<(&str, &str)> = sessions
        .iter()
        .map(|session| (session.id.as_str(), session.activity))
        .collect();
    assert_eq!(order, [("waiting", "needs-you"), ("idle", "idle")]);
}

#[test]
fn a_phone_that_reconnects_needs_no_code() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    fixture.service.closed(1, &fixture.desk);
    fixture.service.opened(2, PHONE);
    let out = fixture.ask(2, r#"{"type":"hello"}"#);
    assert_eq!(out[0], Out::Tell(2, welcome()));
}

#[test]
fn watching_fits_the_terminal_to_the_phone_and_leaving_gives_it_back() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    let out = fixture.ask(
        1,
        r#"{"type":"watch","session":"s1","columns":48,"lines":2}"#,
    );
    assert_eq!(
        out,
        [Out::Tell(
            1,
            Tell::Screen {
                session: "s1".to_owned(),
                screen: screen_showing("s1 screen")
            }
        )]
    );
    fixture.ask(1, r#"{"type":"leave"}"#);
    // Two lines is fewer than a terminal can be, so the fewest is used.
    assert_eq!(fixture.desk.done(), ["fit s1 48x5", "fit s1 own size"]);
}

#[test]
fn a_dropped_link_gives_the_terminal_back_too() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    fixture.ask(1, WATCH_S1);
    fixture.service.closed(1, &fixture.desk);
    assert_eq!(fixture.desk.done().last().unwrap(), "fit s1 own size");
    assert!(!fixture.service.is_linked());
}

#[test]
fn typing_and_keys_reach_the_named_session() {
    let mut fixture = fixture(&[("s1", Activity::NeedsYou)]);
    fixture.paired(1);
    fixture.ask(1, r#"{"type":"type","session":"s1","text":"yes, go on"}"#);
    fixture.ask(1, r#"{"type":"press","session":"s1","key":"enter"}"#);
    fixture.ask(1, r#"{"type":"press","session":"s1","key":"interrupt"}"#);
    fixture.ask(1, r#"{"type":"press","session":"s1","key":"launch"}"#);
    assert_eq!(
        fixture.desk.done(),
        [
            "paste s1 yes, go on".to_owned(),
            format!("press s1 {:?}", Pressed::Key(Pressable::Return)),
            format!("press s1 {:?}", Pressed::Interrupt),
        ]
    );
}

#[test]
fn scrolling_moves_the_named_session_by_at_most_a_message_s_limit() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    fixture.ask(1, r#"{"type":"scroll","session":"s1","lines":12}"#);
    fixture.ask(1, r#"{"type":"scroll","session":"s1","lines":-100000}"#);
    assert_eq!(fixture.desk.done(), ["scroll s1 12", "scroll s1 -500"]);
}

#[test]
fn a_started_session_is_listed_before_the_device_is_told_which_it_is() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    let out = fixture.ask(1, r#"{"type":"start"}"#);
    let [Out::Tell(1, Tell::Sessions { sessions }), Out::Tell(1, Tell::Started { session, .. })] =
        out.as_slice()
    else {
        panic!("expected the sessions, then the started one: {out:?}");
    };
    assert_eq!(session, "s2");
    assert!(sessions.iter().any(|listed| listed.id == "s2"));
}

#[test]
fn keys_are_typed_not_pasted() {
    let mut fixture = fixture(&[("s1", Activity::Idle)]);
    fixture.paired(1);
    fixture.ask(1, r#"{"type":"keys","session":"s1","text":"ls"}"#);
    assert_eq!(fixture.desk.done(), ["keys s1 ls"]);
}

#[test]
fn a_folder_is_listed_from_the_top_of_the_drive_down() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let told = |out: Vec<Out>| match out.as_slice() {
        [Out::Tell(1, tell)] => String::from_utf8(tell.encoded()).unwrap(),
        other => panic!("expected one message: {other:?}"),
    };
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"list"}"#)),
        r#"{"type":"folder","name":"Drive","items":[{"id":"f1","name":"Work","kind":"folder"}]}"#
    );
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"list","folder":"f1"}"#)),
        r#"{"type":"folder","folder":"f1","name":"Work","items":[{"id":"p1","name":"Notes","kind":"page","size":12}]}"#
    );
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"list","folder":"gone"}"#)),
        r#"{"type":"no-folder","folder":"gone"}"#
    );
}

#[test]
fn a_file_is_read_a_piece_at_a_time_as_base64() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let told = |out: Vec<Out>| match out.as_slice() {
        [Out::Tell(1, tell)] => String::from_utf8(tell.encoded()).unwrap(),
        other => panic!("expected one message: {other:?}"),
    };
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"read","file":"p1","length":5}"#)),
        r#"{"type":"bytes","file":"p1","from":0,"size":12,"data":"aGVsbG8="}"#
    );
    assert_eq!(
        told(fixture.ask(
            1,
            r#"{"type":"read","file":"p1","from":7,"length":99999999}"#
        )),
        r#"{"type":"bytes","file":"p1","from":7,"size":12,"data":"cGhvbmU="}"#
    );
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"read","file":"nope","length":5}"#)),
        r#"{"type":"no-file","file":"nope"}"#
    );
}

#[test]
fn a_document_is_its_pages_their_marks_and_its_pictures() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let told = |out: Vec<Out>| match out.as_slice() {
        [Out::Tell(1, tell)] => String::from_utf8(tell.encoded()).unwrap(),
        other => panic!("expected one message: {other:?}"),
    };
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"pages","file":"d1"}"#)),
        r#"{"type":"pages","file":"d1","width":612.0,"height":792.0,"count":2}"#
    );
    // A width no page can be is held to one that can.
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"page","file":"d1","page":1,"width":5}"#)),
        concat!(
            r#"{"type":"marks","file":"d1","page":1,"width":100.0,"marks":"#,
            r#"[{"mark":"picture","frame":[0.0,0.0,100.0,100.0],"picture":0,"crop":[0.0,0.0,0.0,0.0]}]}"#
        )
    );
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"read","file":"d1","picture":0,"length":9}"#)),
        r#"{"type":"bytes","file":"d1","picture":0,"from":0,"size":3,"data":"cG5n"}"#
    );
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"pages","file":"p1"}"#)),
        r#"{"type":"no-pages","file":"p1"}"#
    );
}

#[test]
fn a_table_is_its_sheets_and_a_window_of_rows_no_longer_than_a_message_holds() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let out = fixture.ask(1, r#"{"type":"table","file":"t1"}"#);
    assert_eq!(
        String::from_utf8(match &out[..] {
            [Out::Tell(1, tell)] => tell.encoded(),
            other => panic!("expected one message: {other:?}"),
        })
        .unwrap(),
        r#"{"type":"table","file":"t1","sheets":[{"name":"Prices","columns":["A","B"],"widths":[120.0,56.0],"rows":500}]}"#
    );
    let out = fixture.ask(
        1,
        r#"{"type":"rows","file":"t1","sheet":0,"from":10,"count":100000}"#,
    );
    let [Out::Tell(1, Tell::Rows { from: 10, rows, .. })] = &out[..] else {
        panic!("expected rows: {out:?}");
    };
    assert_eq!(rows.len(), ROWS_MOST);
    assert_eq!(
        rows[0][0].as_ref().map(|cell| cell.text.as_str()),
        Some("10")
    );
    // A wide sheet's rows are more than one message holds: they come in several, none left out.
    let out = fixture.ask(
        1,
        r#"{"type":"rows","file":"wide","sheet":0,"from":10,"count":100}"#,
    );
    assert!(out.len() > 1);
    let mut next = 10;
    for told in &out {
        let Out::Tell(1, tell @ Tell::Rows { from, rows, .. }) = told else {
            panic!("expected rows: {told:?}");
        };
        assert!(tell.encoded().len() <= northroom_link::MOST_MESSAGE_BYTES);
        assert_eq!(*from, next);
        assert!(rows.iter().all(|row| row.len() == 2000));
        next += rows.len();
    }
    assert_eq!(next, 110);
    let out = fixture.ask(1, r#"{"type":"table","file":"p1"}"#);
    assert_eq!(
        out,
        [Out::Tell(
            1,
            Tell::NoTable {
                file: "p1".to_owned()
            }
        )]
    );
}

#[test]
fn only_what_changed_is_sent_again() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    fixture.ask(1, WATCH_S1);
    assert_eq!(fixture.service.changes(&fixture.desk), []);

    fixture
        .desk
        .shows
        .borrow_mut()
        .insert("s1".to_owned(), "new output".to_owned());
    fixture.desk.running.borrow_mut()[0].activity = Activity::NeedsYou;
    let out = fixture.service.changes(&fixture.desk);
    assert!(matches!(&out[0], Out::Tell(1, Tell::Sessions { sessions })
        if sessions[0].activity == "needs-you"));
    assert!(matches!(&out[1], Out::Tell(1, Tell::Screen { screen, .. })
        if *screen == screen_showing("new output")));
    assert_eq!(fixture.service.changes(&fixture.desk), []);
}

#[test]
fn a_watched_session_that_ends_is_reported_gone_once() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    fixture.ask(1, WATCH_S1);
    fixture.desk.running.borrow_mut().clear();
    fixture.desk.shows.borrow_mut().clear();
    let out = fixture.service.changes(&fixture.desk);
    assert_eq!(
        out,
        [
            Out::Tell(1, Tell::Sessions { sessions: vec![] }),
            Out::Tell(
                1,
                Tell::Gone {
                    session: "s1".to_owned()
                }
            )
        ]
    );
    assert_eq!(fixture.service.changes(&fixture.desk), []);
}

#[test]
fn a_forgotten_phone_is_cut_off_and_must_pair_again() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.paired(1);
    fixture.ask(1, WATCH_S1);
    let (out, saved) = fixture.service.forget(&PHONE, &fixture.desk);
    assert!(saved.is_ok());
    assert_eq!(out, [Out::Close(1)]);
    assert_eq!(fixture.desk.done().last().unwrap(), "fit s1 own size");

    fixture.service.opened(2, PHONE);
    let told = Tell::Refused {
        why: Refusal::TakenOut,
        when: Some(fixture.service.devices().gone()[0].when),
    };
    assert_eq!(
        fixture.ask(2, r#"{"type":"hello"}"#),
        [Out::Tell(2, told), Out::Close(2)]
    );
}

#[test]
fn a_forgotten_phone_is_cut_off_though_that_can_t_be_saved() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    // A folder where the file is written takes no bytes.
    let staged = fixture._folder.path().join(FILE).with_extension("writing");
    std::fs::create_dir(staged).unwrap();
    let (out, saved) = fixture.service.forget(&PHONE, &fixture.desk);
    assert!(saved.is_err());
    assert_eq!(out, [Out::Close(1)]);

    fixture.service.opened(2, PHONE);
    let told = Tell::Refused {
        why: Refusal::TakenOut,
        when: Some(fixture.service.devices().gone()[0].when),
    };
    assert_eq!(
        fixture.ask(2, r#"{"type":"hello"}"#),
        [Out::Tell(2, told), Out::Close(2)]
    );
}

#[test]
fn a_message_that_can_t_be_read_ends_the_link() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    assert_eq!(
        fixture.ask(1, "not json"),
        refused(1, Refusal::NotUnderstood)
    );
}

#[test]
fn a_link_through_this_computer_s_own_socket_needs_no_pairing() {
    let mut fixture = fixture(&[("s1", Activity::Working)]);
    fixture.service.opened_here(9);
    let out = fixture.ask(9, r#"{"type":"hello"}"#);
    assert_eq!(out[0], Out::Tell(9, welcome()));
    assert!(matches!(&out[1], Out::Tell(9, Tell::Sessions { sessions }) if sessions.len() == 1));
    // Nothing was paired by it: no device is kept, and a stranger is still turned away.
    assert!(fixture.service.devices().list().is_empty());
    fixture.service.opened(2, STRANGER);
    assert_eq!(
        fixture.ask(2, r#"{"type":"hello"}"#),
        refused(2, Refusal::NotPaired)
    );
}

#[test]
fn ending_a_session_ends_it_and_sends_the_list_without_it() {
    let mut fixture = fixture(&[("s1", Activity::Working), ("s2", Activity::Idle)]);
    fixture.paired(1);
    let out = fixture.ask(1, r#"{"type":"end","session":"s1"}"#);
    assert_eq!(fixture.desk.done(), ["end s1"]);
    let [Out::Tell(1, Tell::Sessions { sessions })] = out.as_slice() else {
        panic!("the sessions are sent again: {out:?}");
    };
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, "s2");
}

#[test]
fn a_session_starts_in_the_folder_a_device_names_or_at_the_top_of_the_drive() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    fixture.ask(1, r#"{"type":"start","folder":"Site"}"#);
    fixture.ask(1, r#"{"type":"start"}"#);
    let folders: Vec<String> = fixture
        .desk
        .sessions()
        .into_iter()
        .map(|running| running.folder)
        .collect();
    assert_eq!(folders, ["Site", "Work"]);
}

#[test]
fn a_file_is_written_piece_by_piece_and_answered_after_the_last() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    // "Hello " and "there", as base64.
    let first = fixture.ask(1, r#"{"type":"write","file":"f1","data":"SGVsbG8g"}"#);
    assert!(first.is_empty(), "nothing is said before the last piece");
    let last = fixture.ask(
        1,
        r#"{"type":"write","file":"f1","from":6,"data":"dGhlcmU=","last":true}"#,
    );
    assert_eq!(
        fixture.desk.done(),
        ["write f1 at 0: Hello ", "write f1 at 6: there"]
    );
    let [Out::Tell(1, told)] = last.as_slice() else {
        panic!("the file's stamp is sent: {last:?}");
    };
    assert_eq!(
        String::from_utf8(told.encoded()).unwrap(),
        r#"{"type":"written","file":"f1","size":11,"changed":7}"#
    );
    // Written by someone else since the device last saw it, the file is kept as it is.
    let kept = fixture.ask(
        1,
        r#"{"type":"write","file":"f1","data":"SGVsbG8g","last":true,"was":{"size":3,"changed":4}}"#,
    );
    let [Out::Tell(1, told)] = kept.as_slice() else {
        panic!("the file's stamp is sent: {kept:?}");
    };
    assert_eq!(
        String::from_utf8(told.encoded()).unwrap(),
        r#"{"type":"kept","file":"f1","size":3,"changed":5}"#
    );
    let same = r#"{"type":"write","file":"f1","data":"SGVsbG8g","last":true,"was":{"size":3,"changed":5}}"#;
    assert!(matches!(
        fixture.ask(1, same).as_slice(),
        [Out::Tell(1, Tell::Written { .. })]
    ));
    // A file that takes nothing, and a piece that is not base64, are refused by name.
    for ask in [
        r#"{"type":"write","file":"locked","data":"SGVsbG8g","last":true}"#,
        r#"{"type":"write","file":"f1","data":"!","last":true}"#,
    ] {
        let out = fixture.ask(1, ask);
        assert!(matches!(
            out.as_slice(),
            [Out::Tell(1, Tell::NoFile { picture: None, .. })]
        ));
    }
}

#[test]
fn a_welcome_says_which_newer_messages_this_computer_takes() {
    let told = String::from_utf8(welcome().encoded()).unwrap();
    assert!(told.starts_with(r#"{"type":"welcome","host":"Mac","version":""#));
    assert!(
        told.ends_with(r#""can":["end","start-in","write","change","notify","history","decide","message","upload","live","resolve","answer","blocks","source","colours","charts","diagrams","models","log","order","lanes","folders","hear","blocks-changed","call","set","output","tabs","compose"]}"#)
    );
}

#[test]
fn a_cell_a_run_and_held_text_are_read_before_they_are_typed_over() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let mut told = |message: &str| match fixture.ask(1, message).as_slice() {
        [Out::Tell(1, tell)] => String::from_utf8(tell.encoded()).unwrap(),
        other => panic!("expected one message: {other:?}"),
    };
    assert_eq!(
        told(r#"{"type":"cell","file":"t1","sheet":0,"row":4,"column":0}"#),
        r#"{"type":"cell","file":"t1","sheet":0,"row":4,"column":0,"text":"row 4"}"#
    );
    assert_eq!(
        told(r#"{"type":"cell","file":"t1","sheet":0,"row":4,"column":1}"#),
        r#"{"type":"cell","file":"t1","sheet":0,"row":4,"column":1,"why":"formula-cell"}"#
    );
    assert_eq!(
        told(r#"{"type":"run","file":"d1","run":"7-9:word/document.xml"}"#),
        r#"{"type":"run","file":"d1","run":"7-9:word/document.xml","text":"word/document.xml at 7"}"#
    );
    // A run that is not named as one, and a file with no run there, say nothing.
    assert_eq!(
        told(r#"{"type":"run","file":"d1","run":"nowhere"}"#),
        r#"{"type":"run","file":"d1","run":"nowhere"}"#
    );
    assert_eq!(
        told(r#"{"type":"held","file":"s1"}"#),
        r#"{"type":"held","file":"s1","text":"Title: Blue Monday\n","labelled":true}"#
    );
    assert_eq!(
        told(r#"{"type":"held","file":"t1"}"#),
        r#"{"type":"held","file":"t1","labelled":false}"#
    );
    // A page's fields come with its marks.
    assert!(told(r#"{"type":"page","file":"d1","page":0,"width":200}"#)
        .ends_with(r#","fields":[{"field":0,"frame":[10.0,20.0,20.0,12.0],"checked":false}]}"#));
}

#[test]
fn a_change_is_made_or_the_file_says_why_not() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let changes = [
        r#"{"type":"set-cell","file":"t1","sheet":0,"row":1,"column":0,"text":"53"}"#,
        r#"{"type":"set-run","file":"d1","run":"7-9:part","text":"Ada"}"#,
        r#"{"type":"set-field","file":"d1","page":0,"field":0,"checked":true}"#,
        r#"{"type":"set-field","file":"d1","page":0,"field":1,"text":"Ada"}"#,
        r#"{"type":"set-held","file":"s1","text":"Title: Low\n"}"#,
        r#"{"type":"turn","file":"i1","clockwise":true}"#,
        r#"{"type":"turn","file":"i1"}"#,
    ];
    for change in changes {
        let out = fixture.ask(1, change);
        let [Out::Tell(1, Tell::Changed { .. })] = out.as_slice() else {
            panic!("{change} was answered {out:?}");
        };
    }
    assert_eq!(
        fixture.desk.done(),
        [
            r#"change t1 Cell { at: CellAt { sheet: 0, row: 1, column: 0 }, text: "53" }"#,
            r#"change d1 Run { run: Origin { part: "part", at: 7..9 }, text: "Ada" }"#,
            "change d1 Field { page: 0, field: 0, value: Checked(true) }",
            r#"change d1 Field { page: 0, field: 1, value: Text("Ada") }"#,
            r#"change s1 Held { text: "Title: Low\n" }"#,
            "change i1 Turn { clockwise: true }",
            "change i1 Turn { clockwise: false }",
        ]
    );
    let mut told = |message: &str| match fixture.ask(1, message).as_slice() {
        [Out::Tell(1, tell)] => String::from_utf8(tell.encoded()).unwrap(),
        other => panic!("expected one message: {other:?}"),
    };
    assert_eq!(
        told(r#"{"type":"set-held","file":"s1","text":"no"}"#),
        r#"{"type":"unchanged","file":"s1","why":"no-room"}"#
    );
    // A run that is not named as one, and a field given both text and a tick, change nothing.
    assert_eq!(
        told(r#"{"type":"set-run","file":"d1","run":"nowhere","text":"x"}"#),
        r#"{"type":"unchanged","file":"d1","why":"value"}"#
    );
    assert_eq!(
        told(r#"{"type":"set-field","file":"d1","page":0,"field":0,"text":"x","checked":true}"#),
        r#"{"type":"unchanged","file":"d1","why":"value"}"#
    );
}

/// The message a phone says where it takes notices with.
fn notify_message() -> String {
    format!(
        r#"{{"type":"notify","token":"{}","sandbox":true,"key":"{}"}}"#,
        "ab".repeat(32),
        "05".repeat(32)
    )
}

impl Fixture {
    /// What `session` is doing now.
    fn does(&self, session: &str, activity: Activity) {
        for running in self.desk.running.borrow_mut().iter_mut() {
            if running.id == session {
                running.activity = activity;
            }
        }
    }

    /// The sessions notices are sent of now, each with the token it goes to.
    /// Each look is five seconds after the last: longer than a notice is held.
    fn noticed(&mut self) -> Vec<(String, String)> {
        self.now += Duration::from_secs(5);
        self.service
            .notices(&self.desk, self.now)
            .into_iter()
            .map(|notice| (notice.about.id, notice.to.token))
            .collect()
    }
}

#[test]
fn a_phone_that_is_away_is_sent_a_notice_when_a_session_comes_to_wait() {
    let mut fixture = fixture(&[("one", Activity::Working), ("two", Activity::NeedsYou)]);
    fixture.paired(1);
    assert!(!fixture.service.takes_notices());
    assert_eq!(
        fixture.ask(1, &notify_message()),
        [Out::Tell(1, Tell::Notifying { on: true })]
    );
    assert!(fixture.service.takes_notices());
    // The first look tells of nothing: what already waits is not news.
    assert_eq!(fixture.noticed(), []);
    // While the phone is connected it shows the sessions itself.
    fixture.does("one", Activity::NeedsYou);
    assert_eq!(fixture.noticed(), []);
    fixture.does("one", Activity::Working);
    fixture.noticed();
    fixture.service.closed(1, &fixture.desk);
    // Away, it is told once of each session that comes to need the person or finishes, when
    // the session has waited a moment.
    fixture.does("one", Activity::Finished);
    let token = "ab".repeat(32);
    assert_eq!(fixture.noticed(), []);
    assert_eq!(fixture.noticed(), [("one".to_owned(), token.clone())]);
    assert_eq!(fixture.noticed(), []);
    fixture.does("one", Activity::Working);
    assert_eq!(fixture.noticed(), []);
    fixture.does("one", Activity::NeedsYou);
    assert_eq!(fixture.noticed(), []);
    assert_eq!(fixture.noticed(), [("one".to_owned(), token.clone())]);
    // An address its maker says is gone is not tried again.
    fixture.service.forget_token(&token);
    fixture.does("one", Activity::Finished);
    assert!(!fixture.service.takes_notices());
    assert_eq!(fixture.noticed(), []);
}

#[test]
fn a_phone_stops_taking_notices_and_a_token_that_is_none_is_not_kept() {
    let mut fixture = fixture(&[("one", Activity::Working)]);
    fixture.paired(1);
    fixture.ask(1, &notify_message());
    assert_eq!(
        fixture.ask(1, r#"{"type":"notify"}"#),
        [Out::Tell(1, Tell::Notifying { on: false })]
    );
    assert!(!fixture.service.takes_notices());
    assert_eq!(
        fixture.ask(1, r#"{"type":"notify","token":"nope","key":"nope"}"#),
        [Out::Tell(1, Tell::Notifying { on: false })]
    );
    assert!(!fixture.service.takes_notices());
}

#[test]
fn a_session_s_history_is_told_a_window_at_a_time_and_a_session_with_none_says_so() {
    let mut fixture = fixture(&[("one", Activity::Finished)]);
    fixture.paired(1);
    let told = |from, parts: &[Part]| {
        [Out::Tell(
            1,
            Tell::History {
                session: "one".to_owned(),
                conversation: "c1".to_owned(),
                from,
                total: 3,
                parts: told(parts.to_vec(), None),
                voice: None,
            },
        )]
    };
    let all = said_parts();
    // The newest, the ones before a part, and the ones from a part on.
    assert_eq!(
        fixture.ask(1, r#"{"type":"history","session":"one","count":2}"#),
        told(1, &all[1..])
    );
    assert_eq!(
        fixture.ask(
            1,
            r#"{"type":"history","session":"one","before":1,"count":2}"#
        ),
        told(0, &all[..1])
    );
    assert_eq!(
        fixture.ask(
            1,
            r#"{"type":"history","session":"one","from":2,"count":50}"#
        ),
        told(2, &all[2..])
    );
    assert_eq!(
        fixture.ask(1, r#"{"type":"history","session":"gone","count":2}"#),
        [Out::Tell(
            1,
            Tell::NoHistory {
                session: "gone".to_owned(),
                agent: None,
            }
        )]
    );
    // As a device reads it.
    let Out::Tell(_, tell) = &told(1, &all[1..])[0] else {
        panic!("a tell");
    };
    assert_eq!(
        String::from_utf8(tell.encoded()).unwrap(),
        concat!(
            r#"{"type":"history","session":"one","conversation":"c1","from":1,"total":3,"#,
            r#""parts":[{"part":"did","steps":["Read money.db"]},{"part":"said","text":"Sorted 41."}]}"#
        )
    );
}

/// A phone asked every two seconds, so a reply came in lumps, up to that long after it was written.
#[test]
fn a_conversation_on_screen_is_told_as_it_is_said_and_only_what_is_new() {
    let mut fixture = fixture(&[("one", Activity::Working)]);
    let waits = Arc::<AtomicUsize>::default();
    fixture.carried_slowly(&waits);
    fixture.paired(1);
    let told_with = |voice: Option<Voice>, conversation: &str, from: usize, all: &[Part]| {
        Out::Tell(
            1,
            Tell::History {
                session: "one".to_owned(),
                conversation: conversation.to_owned(),
                from,
                total: all.len(),
                parts: told(all[from..].to_vec(), None),
                voice,
            },
        )
    };
    let told = |conversation: &str, from, all: &[Part]| told_with(None, conversation, from, all);
    // The first answer says whether the agent has a voice, and what follows only what is new of it.
    let first = |from, all: &[Part]| told_with(Some(Voice::default()), "c1", from, all);
    let says = |fixture: &Fixture, conversation: &str, all: &[Part]| {
        *fixture.desk.said.borrow_mut() = Some((conversation.to_owned(), all.to_vec()));
    };
    let mut all = said_parts();
    // What a device has may have grown while it was away, and not in its last part alone.
    let hear = r#"{"type":"hear","session":"one","from":2,"count":40}"#;
    assert_eq!(fixture.ask(1, hear), [first(0, &all)]);
    assert_eq!(fixture.service.changes(&fixture.desk), [], "nothing new");

    // The last part grows, and then others follow it.
    let said = |text: &str| Part::Said {
        text: text.to_owned(),
    };
    all[2] = said("Sorted 41. All of them are in order.");
    says(&fixture, "c1", &all);
    let grown = fixture.service.changes(&fixture.desk);
    assert_eq!(grown, [told("c1", 2, &all)]);
    all.push(Part::You {
        text: "Thanks".to_owned(),
        pictures: Vec::new(),
    });
    says(&fixture, "c1", &all);
    // Behind much that is still on its way nothing is put, and none of it is lost.
    waits.store(BACKLOG_LEFT_BYTES + 1, Ordering::Relaxed);
    assert_eq!(fixture.service.changes(&fixture.desk), []);
    waits.store(0, Ordering::Relaxed);
    let followed = fixture.service.changes(&fixture.desk);
    assert_eq!(followed, [told("c1", 2, &all)]);
    assert_eq!(fixture.service.changes(&fixture.desk), []);

    // A device that asks for one part at a time still hears of those that follow.
    let one = r#"{"type":"hear","session":"one","count":1}"#;
    assert_eq!(fixture.ask(1, one), [first(3, &all)]);
    let short = all.clone();
    all.push(Part::You {
        text: "One more".to_owned(),
        pictures: Vec::new(),
    });
    says(&fixture, "c1", &all);
    let next = fixture.service.changes(&fixture.desk);
    assert_eq!(next, [told("c1", 3, &all)]);
    all = short;
    says(&fixture, "c1", &all);
    fixture.ask(1, hear);

    // While two speak at once, the part before the last grows too, and is told to its end.
    fixture.desk.grows_from.set(Some(2));
    let from_there = fixture.service.changes(&fixture.desk);
    assert_eq!(from_there, [told("c1", 2, &all)]);
    all[2] = said("Sorted 41. All of");
    says(&fixture, "c1", &all);
    let both = fixture.service.changes(&fixture.desk);
    assert_eq!(both, [told("c1", 2, &all)]);
    all[2] = said("Sorted 41. All of them.");
    says(&fixture, "c1", &all);
    fixture.desk.grows_from.set(None);
    let ended = fixture.service.changes(&fixture.desk);
    assert_eq!(ended, [told("c1", 2, &all)]);
    all[3] = said("Good.");
    says(&fixture, "c1", &all);
    let last = fixture.service.changes(&fixture.desk);
    assert_eq!(last, [told("c1", 3, &all)]);

    // One cut short, and another in its place, are told whole.
    says(&fixture, "c1", &all[..1]);
    let cut = fixture.service.changes(&fixture.desk);
    assert_eq!(cut, [told("c1", 0, &all[..1])]);
    says(&fixture, "c2", &all[..2]);
    let other = fixture.service.changes(&fixture.desk);
    assert_eq!(other, [told("c2", 0, &all[..2])]);

    // Off its screen, nothing of it is told.
    assert_eq!(fixture.ask(1, r#"{"type":"hear"}"#), []);
    says(&fixture, "c2", &all);
    assert_eq!(fixture.service.changes(&fixture.desk), []);
}

#[test]
fn a_device_that_comes_back_is_told_the_last_parts_it_has_again_and_no_more() {
    let mut fixture = fixture(&[("one", Activity::Working)]);
    fixture.paired(1);
    let of = |count: usize| {
        let part = |number| Part::Said {
            text: format!("Part {number}"),
        };
        Some(("c1".to_owned(), (0..count).map(part).collect::<Vec<_>>()))
    };
    let told = |fixture: &mut Fixture, ask: &str| match &fixture.ask(1, ask)[..] {
        [Out::Tell(1, Tell::History { from, parts, .. })] => (*from, parts.len()),
        out => panic!("{out:?}"),
    };
    let hear = r#"{"type":"hear","session":"one","from":29,"count":40}"#;
    *fixture.desk.said.borrow_mut() = of(32);
    assert_eq!(told(&mut fixture, hear), (21, 11));
    // Cut short meanwhile, what is left of it is told from its own end.
    *fixture.desk.said.borrow_mut() = of(25);
    assert_eq!(told(&mut fixture, hear), (0, 25));
    // One with nothing of it here is told as many as it asks for.
    let few = r#"{"type":"hear","session":"one","count":4}"#;
    assert_eq!(told(&mut fixture, few), (21, 4));
}

#[test]
fn a_session_with_nothing_said_yet_says_so_once_and_then_what_is_said() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let none = [Out::Tell(
        1,
        Tell::NoHistory {
            session: "one".to_owned(),
            agent: None,
        },
    )];
    let hear = r#"{"type":"hear","session":"one","count":40}"#;
    assert_eq!(fixture.ask(1, hear), none);
    assert_eq!(fixture.service.changes(&fixture.desk), []);
    let shown = ("one".to_owned(), String::new());
    fixture.desk.shows.borrow_mut().extend([shown]);
    let out = fixture.service.changes(&fixture.desk);
    assert!(
        matches!(&out[..], [Out::Tell(1, Tell::History { from: 0, parts, .. })] if parts.len() == 3),
        "{out:?}"
    );
}

#[test]
fn what_a_device_typed_is_looked_for_until_a_program_had_time_to_show_it() {
    let mut fixture = fixture(&[("s1", Activity::Idle)]);
    let waits = Arc::<AtomicUsize>::default();
    fixture.carried_slowly(&waits);
    fixture.paired(1);
    let typed = r#"{"type":"keys","session":"s1","text":"l"}"#;
    fixture.ask(1, typed);
    assert!(!fixture.service.awaits_echo(fixture.now), "nothing watched");
    fixture.ask(1, WATCH_S1);
    fixture.ask(1, typed);
    assert!(fixture.service.awaits_echo(fixture.now));
    let echoes = |fixture: &mut Fixture| fixture.service.echoes(&fixture.desk, fixture.now);
    assert_eq!(echoes(&mut fixture), [], "it shows nothing yet");
    let shown = ("s1".to_owned(), "$ l".to_owned());
    fixture.desk.shows.borrow_mut().extend([shown]);
    let screen = Tell::Screen {
        session: "s1".to_owned(),
        screen: screen_showing("$ l"),
    };
    // On a link where much still waits, one more screen would only come later.
    waits.store(BACKLOG_LEFT_BYTES + 1, Ordering::Relaxed);
    assert_eq!(echoes(&mut fixture), []);
    waits.store(0, Ordering::Relaxed);
    assert_eq!(echoes(&mut fixture), [Out::Tell(1, screen)]);
    fixture.now += ECHO_WITHIN;
    assert!(!fixture.service.awaits_echo(fixture.now));
}

#[test]
fn an_agent_is_called_once_and_what_connects_the_call_is_told_once() {
    let mut fixture = fixture(&[("one", Activity::Idle)]);
    fixture.paired(1);
    let call = r#"{"type":"call","token":"k","session":"one","conversation":"c1","offer":"v=0"}"#;
    let called = [receipt(1, "k".to_owned(), Some(String::new()))];
    assert_eq!(fixture.ask(1, call), called);
    // Said again, as its answer was lost, it calls no second time.
    assert_eq!(fixture.ask(1, call), called);
    let left = r#"{"type":"call","token":"l","session":"one","conversation":"c0","offer":"v=0"}"#;
    assert_eq!(fixture.ask(1, left), [receipt(1, "l".to_owned(), None)]);
    let ends = r#"{"type":"hang-up","token":"k","session":"one","conversation":"c1"}"#;
    assert_eq!(fixture.ask(1, ends), []);
    let ordered = [
        r#"order one Call { id: "k", offer: "v=0" }"#,
        r#"order one HangUp("k")"#,
    ];
    assert_eq!(fixture.desk.done(), ordered);

    let voice = |told: &[Out]| match told {
        [Out::Tell(1, tell @ Tell::History { .. })] => {
            serde_json::to_value(tell).unwrap()["voice"].clone()
        }
        other => panic!("{other:?}"),
    };
    fixture.desk.voice.borrow_mut().offers = true;
    let hear = r#"{"type":"hear","session":"one","count":40}"#;
    let offers = serde_json::json!({ "offers": true });
    assert_eq!(voice(&fixture.ask(1, hear)), offers);
    fixture.desk.voice.borrow_mut().call = Some(Call {
        id: "k".to_owned(),
        answer: Some("v=0 a".to_owned()),
        over: None,
    });
    let on = serde_json::json!({ "offers": true, "call": { "id": "k", "answer": "v=0 a" } });
    assert_eq!(voice(&fixture.service.changes(&fixture.desk)), on);
    // What is said in the call comes without it.
    let mut all = said_parts();
    all.push(Part::Said {
        text: "Hello".to_owned(),
    });
    *fixture.desk.said.borrow_mut() = Some(("c1".to_owned(), all));
    let said = voice(&fixture.service.changes(&fixture.desk));
    assert_eq!(said, serde_json::Value::Null);
}

#[test]
fn what_an_agent_said_comes_with_its_code_in_colours_when_the_device_says_its_grounds() {
    let parts = vec![
        Part::Said {
            text: "Old:\n\n```rust\nfn old() {}\n```\n".to_owned(),
        },
        Part::Did {
            steps: vec!["Edit main.rs".to_owned()],
        },
        Part::Said {
            text: "New:\n\n```ts\nlet b = 1;\n```\n".to_owned(),
        },
    ];
    let plain = told(parts.clone(), None);
    assert!(plain.iter().all(|part| part.code.is_empty()));
    let grounds = Grounds {
        light: "#ffffff".to_owned(),
        dark: "#1c1c1e".to_owned(),
    };
    let coloured = told(parts, Some(&grounds));
    let codes: Vec<Vec<&str>> = coloured
        .iter()
        .map(|part| part.code.iter().map(|code| code.text.as_str()).collect())
        .collect();
    assert_eq!(codes, [vec!["fn old() {}"], vec![], vec!["let b = 1;"]]);
    let json = serde_json::to_value(&coloured[2]).unwrap();
    assert_eq!(json["part"], "said");
    assert_eq!(json["code"][0]["text"], "let b = 1;");
    assert!(json["code"][0]["dark"]["runs"].is_array());
}

#[test]
fn a_chart_a_model_and_a_file_s_colours_are_asked_for_and_a_desk_without_them_says_so() {
    let mut fixture = fixture(&[("one", Activity::Idle)]);
    fixture.paired(1);
    let grounds = r##""grounds":{"light":"#ffffff","dark":"#000000"}"##;
    assert_eq!(
        fixture.ask(
            1,
            &format!(
                r#"{{"type":"chart","file":"t1","sheet":0,"chart":2,"width":320,"height":200,{grounds}}}"#
            )
        ),
        [Out::Tell(
            1,
            Tell::NoChart {
                file: "t1".to_owned(),
                sheet: 0,
                chart: 2,
            }
        )]
    );
    assert_eq!(
        fixture.ask(1, r#"{"type":"model","file":"m1"}"#),
        [Out::Tell(
            1,
            Tell::NoModel {
                file: "m1".to_owned()
            }
        )]
    );
    assert_eq!(
        fixture.ask(
            1,
            r#"{"type":"scene","file":"m1","from":0,"length":1048576}"#
        ),
        [Out::Tell(
            1,
            Tell::NoScene {
                file: "m1".to_owned()
            }
        )]
    );
    assert_eq!(
        fixture.ask(1, &format!(r#"{{"type":"colours","file":"f1",{grounds}}}"#)),
        [Out::Tell(
            1,
            Tell::NoColours {
                file: "f1".to_owned()
            }
        )]
    );
}

#[test]
fn a_diagram_is_drawn_from_its_source_for_a_paired_device_alone() {
    let mut fixture = fixture(&[]);
    let ask = |source: &str| {
        format!(
            r##"{{"type":"diagram","token":"d1","source":"{source}","light":{{"ground":"#ffffff","ink":"#000000"}},"dark":{{"ground":"#000000","ink":"#ffffff"}}}}"##
        )
    };
    let drawn = |out: &[Out]| matches!(out, [Out::Tell(1, Tell::Diagram { .. })]);
    assert!(!drawn(&fixture.ask(1, &ask("flowchart TD\\n A --> B"))));
    fixture.paired(1);
    let out = fixture.ask(1, &ask("flowchart TD\\n A --> B"));
    assert!(drawn(&out), "{out:?}");
    let [Out::Tell(1, tell)] = out.as_slice() else {
        panic!("expected one message: {out:?}");
    };
    let told = String::from_utf8(tell.encoded()).unwrap();
    assert!(
        told.starts_with(r#"{"type":"diagram","token":"d1","light":{"svg":"<svg"#),
        "{told}"
    );
    assert!(matches!(
        fixture.ask(1, &ask("no diagram at all")).as_slice(),
        [Out::Tell(1, Tell::NoDiagram { token, why })] if token == "d1" && !why.is_empty()
    ));
}

#[test]
fn the_log_of_an_agent_a_session_s_agent_started_is_kept_no_more_so_a_phone_asking_gets_none() {
    let mut fixture = fixture(&[("one", Activity::Working)]);
    fixture.paired(1);
    // A phone that opened an agent's log before ADR-0026 asks for it by the agent's id: it is
    // told there is none, not the session's own conversation in its place.
    assert_eq!(
        fixture.ask(
            1,
            r#"{"type":"history","session":"one","agent":"a1","count":40}"#
        ),
        [Out::Tell(
            1,
            Tell::NoHistory {
                session: "one".to_owned(),
                agent: Some("a1".to_owned()),
            }
        )]
    );
}

#[test]
fn a_phone_decision_can_only_answer_the_review_that_was_shown() {
    let mut fixture = fixture(&[("agent", Activity::NeedsYou)]);
    fixture.paired(1);
    let out = fixture.ask(
        1,
        r#"{"type":"decide","session":"agent","token":"stale","allow":true}"#,
    );
    let [Out::Tell(1, answer)] = out.as_slice() else {
        panic!("expected receipt")
    };
    let reply: serde_json::Value = serde_json::from_slice(&answer.encoded()).unwrap();
    assert_eq!(reply["type"], "receipt");
    assert_eq!(reply["token"], "stale");
    assert_eq!(reply["ok"], false);
    assert!(fixture.desk.done().is_empty());
}

#[test]
fn a_phone_s_answer_reaches_the_desk_and_is_receipted_by_the_offer_s_token() {
    let mut fixture = fixture(&[("agent", Activity::NeedsYou)]);
    fixture.paired(1);
    let mut receipt = |message: &str| {
        let out = fixture.ask(1, message);
        let [Out::Tell(1, answer)] = out.as_slice() else {
            panic!("expected receipt")
        };
        let reply: serde_json::Value = serde_json::from_slice(&answer.encoded()).unwrap();
        assert_eq!(reply["type"], "receipt");
        (reply["token"].clone(), reply["ok"].clone())
    };
    assert_eq!(
        receipt(r#"{"type":"answer","session":"agent","token":"stale","choice":1}"#),
        ("stale".into(), false.into())
    );
    assert_eq!(
        receipt(r#"{"type":"answer","session":"agent","token":"shown","choice":1}"#),
        ("shown".into(), true.into())
    );
    assert_eq!(
        receipt(
            r#"{"type":"answer","session":"agent","token":"shown","answers":[{"picks":[0],"words":"Attic"}]}"#
        ),
        ("shown".into(), true.into())
    );
    assert_eq!(
        fixture.desk.done(),
        [
            "answer agent Choice(1)",
            r#"answer agent Answers([Answered { picks: [0], words: Some("Attic") }])"#,
        ]
    );
}

#[test]
fn phone_imports_are_scoped_to_a_link_and_never_accept_paths_or_missing_bytes() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    fixture.paired(2);
    let mut ask = |link, name: &str, from, last| {
        let message = serde_json::json!({"type":"upload","token":"chunk","name":name,"from":from,"last":last,"data":"QUJD"});
        let replies = fixture.ask(link, &message.to_string());
        let [Out::Tell(_, answer)] = replies.as_slice() else {
            panic!("expected upload receipt")
        };
        let reply: serde_json::Value = serde_json::from_slice(&answer.encoded()).unwrap();
        assert_eq!(reply["type"], "receipt");
        reply["ok"].as_bool().unwrap()
    };
    assert!(!ask(1, "../lost.txt", 0, true));
    assert!(ask(1, "notes.txt", 0, false));
    assert!(!ask(2, "notes.txt", 3, true));
    assert!(!ask(1, "notes.txt", 4, true));
    assert!(ask(1, "notes.txt", 0, false));
    assert!(ask(1, "notes.txt", 3, true));
    assert_eq!(fixture.desk.done(), ["import notes.txt ABCABC"]);
}

#[test]
fn a_reply_link_is_a_drive_file_not_an_external_path() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let out = fixture.ask(
        1,
        r#"{"type":"resolve","token":"link","path":"../other.txt"}"#,
    );
    assert!(matches!(
        out.as_slice(),
        [Out::Tell(1, Tell::Receipt { ok: false, .. })]
    ));
}

#[test]
fn a_host_without_the_bridge_does_not_offer_live_composition() {
    let mut fixture = fixture(&[]);
    fixture.service.has_bridge = false;
    fixture.paired(1);
    let out = fixture.ask(1, r#"{"type":"hello"}"#);
    let Out::Tell(_, Tell::Welcome { can, .. }) = &out[0] else {
        panic!("welcome")
    };
    assert!(!can.contains(&"compose"));
    assert!(can.contains(&"upload"));
    assert!(can.contains(&"answer"));
}

/// A page that shows a page of its subfolder in a frame, as a tab bar of pages does.
fn live_fixture() -> (Fixture, tempfile::TempDir) {
    let drive = tempfile::tempdir().unwrap();
    std::fs::create_dir(drive.path().join("Tasks")).unwrap();
    std::fs::write(
        drive.path().join("Apps.html"),
        r#"<iframe src="Tasks/To do.html"></iframe>"#,
    )
    .unwrap();
    std::fs::write(drive.path().join("Tasks/To do.html"), "<p>Milk</p>").unwrap();
    std::fs::write(drive.path().join("notes.txt"), "not a page").unwrap();
    let mut fixture = fixture(&[]);
    fixture
        .desk
        .pages
        .borrow_mut()
        .insert("apps".to_owned(), drive.path().join("Apps.html"));
    fixture.paired(1);
    (fixture, drive)
}

#[test]
fn an_html_file_runs_as_a_live_page_whose_requests_this_computer_answers() {
    let (mut fixture, _drive) = live_fixture();
    let out = fixture.ask(1, r#"{"type":"live","file":"apps"}"#);
    let [Out::Tell(1, Tell::Live { live, entry, .. })] = out.as_slice() else {
        panic!("{out:?}");
    };
    assert_eq!(entry, "nr://files/Apps.html");
    let fetch = format!(
        r#"{{"type":"fetch","live":"{live}","request":3,"url":"nr://files/Tasks/To%20do.html"}}"#
    );
    let out = fixture.ask(1, &fetch);
    let [Out::Tell(
        1,
        Tell::Fetched {
            request: 3,
            status: Some(200),
            data,
            ..
        },
    )] = out.as_slice()
    else {
        panic!("{out:?}");
    };
    let page = crate::remote::bytes::read(data).unwrap();
    assert!(String::from_utf8(page).unwrap().contains("<p>Milk</p>"));
    // Closed, it answers no more.
    fixture.ask(1, &format!(r#"{{"type":"close-live","live":"{live}"}}"#));
    let out = fixture.ask(1, &fetch);
    assert!(
        matches!(
            out.as_slice(),
            [Out::Tell(
                1,
                Tell::Fetched {
                    status: Some(410),
                    ..
                }
            )]
        ),
        "{out:?}"
    );
}

/// A request may wait seconds on a database, and the service is held while it answers: so it
/// only says what to answer, and the page's file is read when the answer is made, after.
#[test]
fn a_live_page_s_request_is_answered_after_the_service_has_let_go() {
    let (mut fixture, drive) = live_fixture();
    let out = fixture.ask(1, r#"{"type":"live","file":"apps"}"#);
    let [Out::Tell(1, Tell::Live { live, .. })] = out.as_slice() else {
        panic!("{out:?}");
    };
    let fetch = format!(
        r#"{{"type":"fetch","live":"{live}","request":3,"url":"nr://files/Tasks/To%20do.html"}}"#
    );
    let out = fixture
        .service
        .message(1, fetch.as_bytes(), &fixture.desk, fixture.now);
    let [Out::Fetch(1, fetch)] = out.as_slice() else {
        panic!("{out:?}");
    };
    std::fs::write(drive.path().join("Tasks/To do.html"), "<p>Eggs</p>").unwrap();
    let Tell::Fetched { data, .. } = fetch.clone().answer() else {
        panic!("not an answer");
    };
    let page = String::from_utf8(crate::remote::bytes::read(&data).unwrap()).unwrap();
    assert!(page.contains("<p>Eggs</p>"), "{page}");
}

#[test]
fn a_file_that_is_no_html_file_of_the_drive_runs_as_no_live_page() {
    let (mut fixture, _drive) = live_fixture();
    let out = fixture.ask(1, r#"{"type":"live","file":"notes"}"#);
    assert_eq!(
        out,
        [Out::Tell(
            1,
            Tell::NoLive {
                file: "notes".to_owned()
            }
        )]
    );
}

#[test]
fn a_live_page_that_reloads_is_told_with_the_other_changes_and_goes_with_its_link() {
    let (mut fixture, drive) = live_fixture();
    let out = fixture.ask(1, r#"{"type":"live","file":"apps"}"#);
    let [Out::Tell(1, Tell::Live { live, .. })] = out.as_slice() else {
        panic!("{out:?}");
    };
    let live = live.clone();
    fixture.ask(
        1,
        &format!(r#"{{"type":"fetch","live":"{live}","request":1,"url":"nr://files/Tasks/To%20do.html"}}"#),
    );
    assert!(fixture.service.changes(&fixture.desk).is_empty());
    let read = drive.path().join("Tasks/To do.html");
    std::fs::write(&read, "<p>Milk and eggs</p>").unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&read)
        .and_then(|file| file.set_modified(later))
        .unwrap();
    let out = fixture.service.changes(&fixture.desk);
    assert_eq!(
        out,
        [Out::Tell(
            1,
            Tell::LiveChanged {
                live: live.clone(),
                reload: true
            }
        )]
    );
    assert!(
        fixture.service.changes(&fixture.desk).is_empty(),
        "told once"
    );
    fixture.service.closed(1, &fixture.desk);
    fixture.service.opened(1, PHONE);
    fixture.ask(1, r#"{"type":"hello"}"#);
    let out = fixture.ask(
        1,
        &format!(r#"{{"type":"fetch","live":"{live}","request":2,"url":"nr://files/Apps.html"}}"#),
    );
    assert!(
        matches!(
            out.as_slice(),
            [Out::Tell(
                1,
                Tell::Fetched {
                    status: Some(410),
                    ..
                }
            )]
        ),
        "a new link runs none of the old one's pages: {out:?}"
    );
}

#[test]
fn a_page_is_typed_in_as_blocks_and_a_batch_sent_again_on_a_new_link_is_made_once() {
    let mut fixture = fixture(&[]);
    let path = fixture._folder.path().join("Notes.md");
    std::fs::write(&path, "First line\n").unwrap();
    fixture
        .desk
        .page_files
        .borrow_mut()
        .insert("notes".into(), path.clone());
    fixture.paired(1);
    let out = fixture.ask(1, r#"{"type":"blocks","file":"notes"}"#);
    let [Out::Tell(
        1,
        Tell::Blocks {
            revision: 1,
            blocks: Some(blocks),
            ..
        },
    )] = out.as_slice()
    else {
        panic!("the page's blocks: {out:?}");
    };
    let id = blocks[0].id.clone();
    let edit = format!(
        r#"{{"type":"edit-blocks","file":"notes","batch":1,"steps":[{{"do":"type","block":"{id}","from":10,"to":10,"text":", typed"}}]}}"#
    );
    let out = fixture.ask(1, &edit);
    assert!(matches!(
        out.as_slice(),
        [Out::Tell(
            1,
            Tell::Blocks {
                batch: Some(1),
                undo: true,
                ..
            }
        )]
    ));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "First line, typed\n"
    );
    // The link ends and comes back: the batch the device sent again is not made again.
    fixture.service.closed(1, &fixture.desk);
    fixture.service.opened(2, PHONE);
    fixture.ask(2, r#"{"type":"hello"}"#);
    fixture.ask(2, &edit);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "First line, typed\n"
    );
    let writes = fixture
        .desk
        .done()
        .iter()
        .filter(|done| done.starts_with("write page"))
        .count();
    assert_eq!(writes, 1);
    // A file that is no page is said to be none.
    let out = fixture.ask(2, r#"{"type":"blocks","file":"other"}"#);
    assert!(matches!(
        out.as_slice(),
        [Out::Tell(2, Tell::NoBlocks { .. })]
    ));
    assert!(fixture
        .ask(2, r#"{"type":"close-blocks","file":"notes"}"#)
        .is_empty());
}

#[test]
fn a_page_someone_else_changes_is_told_to_every_link_of_the_device_that_has_it_open() {
    let mut fixture = fixture(&[]);
    let path = fixture._folder.path().join("Notes.md");
    std::fs::write(&path, "First line\n").unwrap();
    fixture
        .desk
        .page_files
        .borrow_mut()
        .insert("notes".into(), path.clone());
    fixture.paired(1);
    fixture.ask(1, r#"{"type":"blocks","file":"notes"}"#);
    // The device changed networks: its old link is not known to be gone yet.
    fixture.service.opened(2, PHONE);
    fixture.ask(2, r#"{"type":"hello"}"#);
    assert!(fixture.service.changes(&fixture.desk).is_empty());
    std::fs::write(&path, "First line, by the agent\n").unwrap();
    let told = |link| {
        Out::Tell(
            link,
            Tell::BlocksChanged {
                file: "notes".into(),
            },
        )
    };
    let out = fixture.service.changes(&fixture.desk);
    assert_eq!(out, [told(1), told(2)]);
    let [Out::Tell(_, tell), _] = out.as_slice() else {
        panic!("{out:?}");
    };
    assert_eq!(
        String::from_utf8(tell.encoded()).unwrap(),
        r#"{"type":"blocks-changed","file":"notes"}"#
    );
    assert!(
        fixture.service.changes(&fixture.desk).is_empty(),
        "told once"
    );
    fixture.ask(2, r#"{"type":"close-blocks","file":"notes"}"#);
    std::fs::write(&path, "Written once it was left\n").unwrap();
    assert!(fixture.service.changes(&fixture.desk).is_empty());
}

#[test]
fn a_file_with_a_view_of_its_own_is_said_to_have_a_source_and_as_it_is_now() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let told = |out: Vec<Out>| match out.as_slice() {
        [Out::Tell(1, tell)] => String::from_utf8(tell.encoded()).unwrap(),
        other => panic!("expected one message: {other:?}"),
    };
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"source","file":"logo"}"#)),
        r#"{"type":"source","file":"logo","size":120,"changed":1700000000000}"#
    );
    assert_eq!(
        told(fixture.ask(1, r#"{"type":"source","file":"notes"}"#)),
        r#"{"type":"no-source","file":"notes"}"#
    );
}

#[test]
fn a_hidden_file_may_be_said_with_a_message_but_not_put_in_the_drive() {
    let mut fixture = fixture(&[]);
    fixture.paired(1);
    let mut taken = |name: &str, beside: bool| {
        let message = serde_json::json!({ "type": "upload", "token": "t", "name": name, "from": 0,
            "last": true, "data": "QUJD", "beside": beside });
        match fixture.ask(1, &message.to_string()).pop() {
            Some(Out::Tell(_, Tell::Receipt { value, .. })) => value,
            other => panic!("no receipt: {other:?}"),
        }
    };
    assert_eq!(taken(".env", true).as_deref(), Some("/brought/.env"));
    assert_eq!(taken("..", true), None);
    assert_eq!(taken("a/b", true), None);
    assert_eq!(taken(".env", false), None);
}

#[test]
fn the_program_that_serves_next_starts_no_second_session_for_one_asking() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(crate::remote::done::FILE);
    let start = r#"{"type":"start","token":"t1"}"#;
    let mut before = fixture(&[]);
    before.service.after(Done::open(&path));
    before.paired(1);
    before.ask(1, start);

    // The app takes the host's place before the answer has crossed, and has its sessions.
    let mut after = fixture(&[]);
    after.service.after(Done::open(&path));
    after.desk = before.desk;
    after.paired(1);
    let told = after.ask(1, start);
    let started = Tell::Started {
        session: "s1".to_owned(),
        token: Some("t1".to_owned()),
    };
    assert_eq!(told, [Out::Tell(1, started)]);
    assert_eq!(after.desk.sessions().len(), 1);
}

#[test]
fn a_long_listing_is_told_in_messages_a_link_carries() {
    let data = "abcdefgh".repeat(LISTING_PART_BYTES / 8 * 2 + 1);
    let mut whole = String::new();
    let mut follows = Vec::new();
    for part in listing_parts("Films", "/Work/Films", &data) {
        assert!(part.encoded().len() < LISTING_PART_BYTES + 1024);
        let Tell::Listing { data, more, .. } = part else {
            panic!("a listing");
        };
        whole.push_str(&data);
        follows.push(more);
    }
    assert_eq!(follows, [true, true, false]);
    assert_eq!(whole, data);
    assert_eq!(listing_parts("", "/Work", "").count(), 1);
}

#[test]
fn the_pictures_the_person_sent_come_with_their_size_and_their_names_for_an_older_device() {
    let folder = tempfile::tempdir().expect("folder");
    let shot = folder.path().join("ab12.png");
    let png = crate::deck::picture::encode_png(3, 2, &[255; 24]);
    std::fs::write(&shot, png).expect("a picture");
    let picture = |path: &std::path::Path, name: &str| crate::sessions::history::Picture {
        path: path.to_string_lossy().into_owned(),
        name: name.to_owned(),
    };
    let gone = folder.path().join("gone.png");
    let asked = Part::You {
        text: "Look".to_owned(),
        pictures: vec![picture(&shot, "Screenshot.png"), picture(&gone, "Gone.png")],
    };
    let grounds = Grounds {
        light: "#ffffff".to_owned(),
        dark: "#1c1c1e".to_owned(),
    };
    // The same whether or not the device draws code in colours.
    for grounds in [None, Some(&grounds)] {
        let sent = told(vec![asked.clone()], grounds);
        let file = shot
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        assert_eq!(
            serde_json::to_value(&sent[0]).unwrap(),
            serde_json::json!({
                "part": "you",
                "text": "Look\n\nScreenshot.png, Gone.png",
                "words": "Look\n\nGone.png",
                "pictures": [{ "file": file, "name": "Screenshot.png", "width": 3, "height": 2 }],
            })
        );
    }
    // With none, there is nothing new to read.
    let plain = told(said_parts(), Some(&grounds));
    assert_eq!(
        serde_json::to_value(&plain[0]).unwrap(),
        serde_json::json!({ "part": "you", "text": "Sort them" })
    );
}

/// Another computer names a widget's file as it was told it, with `/` between the names, and on
/// Windows that is no path of the drive: each change made there took every widget off here.
#[test]
fn home_arranged_on_another_computer_keeps_its_widgets_here() {
    use crate::window::widgets::Cells;
    let (drive, kept) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::create_dir(drive.path().join("Tasks")).unwrap();
    for page in ["Daily reports.html", "Tasks/To do.html"] {
        std::fs::write(drive.path().join(page), "<p>x</p>").unwrap();
    }
    let workspace = crate::workspace::Workspace::open(drive.path(), kept.path()).unwrap();
    let mut window = Columns::open(workspace).unwrap();
    for page in ["Daily reports.html", "Tasks/To do.html"] {
        let id = window.workspace().id_at(&drive.path().join(page)).unwrap();
        assert!(window.pin_widget(&id, None));
    }
    let mut pinned = window.look().widgets;
    pinned.pages[1].cells = Cells::new(30, 20, 12, 8);

    let mut computer = fixture(&[]);
    *computer.desk.window.borrow_mut() = Some(window);
    computer.paired(1);
    let told = computer.ask(1, r#"{"type":"folders","folders":[]}"#);
    let mut look = told
        .iter()
        .find_map(|out| match out {
            Out::Tell(_, tell @ Tell::DriveLook { .. }) => serde_json::to_value(tell).ok(),
            _ => None,
        })
        .expect("how its Home is");
    let home = |desk: &FakeDesk| {
        let mut now = desk.drive_look().unwrap().widgets;
        now.pages.iter_mut().for_each(|page| page.id.clear());
        now
    };
    pinned.pages.iter_mut().for_each(|page| page.id.clear());

    // One widget is moved there, which says how all of Home is from then on.
    look["token"] = "moved".into();
    look["widgets"]["pages"][1]["cells"] =
        serde_json::json!({"x": 30, "y": 20, "width": 12, "height": 8, "page": 0});
    computer.ask(1, &look.to_string());
    assert_eq!(home(&computer.desk), pinned);

    // What can't be read as a path changes nothing, rather than take that widget off.
    look["token"] = "unread".into();
    look["widgets"]["pages"][0]["path"] = "Daily reports.html".into();
    computer.ask(1, &look.to_string());
    assert_eq!(home(&computer.desk), pinned);
}
