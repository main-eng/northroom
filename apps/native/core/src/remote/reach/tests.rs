mod family;
#[cfg(unix)]
mod wakes;

use super::*;
use crate::columns::{Columns, Opening, Shows};
use crate::remote::alike::tests::Worn;
use crate::remote::run::tests::OneTerminal;
use crate::remote::run::Link;
use std::net::SocketAddr;

const WAIT: Duration = Duration::from_secs(20);

/// `link` with the computer's addresses swapped for this machine's own, where the test's host
/// listens.
fn local(link: &str) -> String {
    let mut invite = Invite::parse(link).expect("the link reads back");
    invite.direct = invite
        .direct
        .iter()
        .map(|bound| SocketAddr::from(([127, 0, 0, 1], bound.port())))
        .collect();
    invite.link()
}

fn quiet() -> Events {
    Events {
        changed: Box::new(|| {}),
        started: Box::new(|_, _, _| {}),
        ended: Box::new(|_, _| {}),
        opened: Box::new(|_, _| {}),
        let_go: Box::new(|_| {}),
        failed: Box::new(|_| {}),
        look: Box::new(Worn::default()),
        family: Box::new(NoFamily),
    }
}

/// A computer whose person's devices are no set.
struct NoFamily;

impl Family for NoFamily {
    fn set(&self) -> Option<Set> {
        None
    }

    fn joined(&self, _name: &str) {}

    fn not_joined(&self, _name: &str) {}

    fn heard(&self, _said: &Set) {}

    fn taken_out(&self, _device: &str) {}
}

/// Waits until `look` finds something.
fn found<T>(what: &str, look: impl Fn() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(started.elapsed() < WAIT, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn connected(reach: &Reach) -> Seen {
    found("the computer is connected and lists a session", || {
        reach
            .computers()
            .into_iter()
            .find(|seen| seen.standing == Standing::Connected && !seen.sessions.is_empty())
    })
}

fn view() -> ViewSize {
    ViewSize {
        width: 800,
        height: 240,
        cell: crate::terminal::frame::CellMetrics {
            width: 16.0,
            height: 30.0,
            baseline: 22.0,
            stroke: 1.0,
        },
    }
}

fn palette() -> Palette {
    Palette::on([17, 17, 17], [238, 238, 240], [60, 60, 90])
}

#[test]
fn a_link_ends_once_the_rules_forbid_it_and_is_made_again_once_they_do_not() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desk = OneTerminal::default();
    let named = "Desktop".to_owned();
    let link = Link::start(there.path(), Relays::None, named, desk.clone()).unwrap();
    let reach = Reach::open(here.path(), "Laptop".to_owned(), quiet());
    assert!(reach.pair(&local(&link.invite().unwrap())));
    let seen = connected(&reach);
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();

    // What `rules_changed` does once a rule forbids links.
    let bar = |barred| {
        reach.inner.barred.store(barred, Ordering::Relaxed);
        reach.inner.bell.ring();
    };
    bar(true);
    let is_linked = || link.devices_seen().iter().any(|(_, connected)| *connected);
    found("the other computer sees it end", || {
        (!is_linked()).then_some(())
    });
    let still = found("and so does this one", || {
        let still = reach.computers().remove(0);
        (still.standing != Standing::Connected).then_some(still)
    });
    assert_eq!((still.name.as_str(), still.key), ("Desktop", seen.key));
    assert_eq!(link.devices().len(), 1, "it stays paired");

    bar(false);
    connected(&reach);
    desk.writes(b", and back");
    found("the terminal goes on", || {
        terminal.transcript().contains("and back").then_some(())
    });
}

/// A computer's drive as the window of this one shows it, with what the app does as it changes.
struct Window {
    reach: Reach,
    key: String,
    columns: Columns,
}

impl Window {
    fn looks(&mut self) -> Vec<String> {
        self.columns.refresh().unwrap();
        let files = self.columns.open_files();
        let beside = files.iter().filter_map(|file| file.parent());
        let mut folders = self.columns.directories();
        folders.extend(beside.map(Path::to_owned));
        self.reach.view(&self.key, folders, files);
        let (reach, key) = (&self.reach, &self.key);
        let is_there = |shows: &Shows| match shows {
            Shows::File(path) => reach.is_there(key, path),
            Shows::Session(_) => true,
        };
        if let Some(told) = reach.tabs(key) {
            self.columns.meet_tabs(told, is_there);
        }
        if let Some((was, now)) = self.columns.tabs_to_ask(is_there) {
            reach.set_tabs(key, was, now);
        }
        titles(&self.columns)
    }
}

/// The names of the tabs, with a dot after each that waits for the person.
fn titles(columns: &Columns) -> Vec<String> {
    let dot = |at| if columns.tab_unseen(at) { "." } else { "" };
    let tabs = 0..columns.tab_count();
    tabs.map(|at| columns.tab_title(at) + dot(at)).collect()
}

fn columns(drive: &Path, kept: &Path) -> Columns {
    Columns::open(crate::workspace::Workspace::open(drive, kept).unwrap()).unwrap()
}

#[test]
fn a_page_an_agent_opens_while_this_computer_is_away_waits_in_a_tab_once_it_is_back() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| {
        let path = folder.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    };
    let there = at("Work");
    std::fs::write(there.join("Notes.md"), "# Notes\n").unwrap();
    let desk = OneTerminal::default();
    *desk.drive.relock() = Some(there.canonicalize().unwrap());
    let opens = |name: &str| {
        let mut window = desk.window.relock();
        let window = window.as_mut().unwrap();
        let path = there.join(name).canonicalize().unwrap();
        window.open_from_outside(&path, Opening::Behind).unwrap();
    };
    *desk.window.relock() = Some(columns(&there, &at("kept there")));
    opens("Notes.md");

    let named = "Desk".to_owned();
    let link = Link::start(&at("there"), Relays::None, named, desk.clone()).unwrap();
    let reach = Reach::open(&at("here"), "Laptop".to_owned(), quiet());
    assert!(reach.pair(&local(&link.invite().unwrap())));
    let key = connected(&reach).key;
    let (drive, _) = found("its drive is here", || reach.drive(&key));
    let mut shown = columns(&drive, &at("kept here"));
    shown.is_of(&key);
    let here = Mutex::new(Window {
        reach,
        key,
        columns: shown,
    });
    let both_show = |what: &str, tabs: &[&str]| {
        found(what, || {
            let here = here.relock().looks();
            let there = titles(desk.window.relock().as_ref().unwrap());
            (here == tabs && there == tabs).then_some(())
        });
    };
    both_show("what is open there is open here", &["Notes."]);

    // The laptop is closed. An agent makes a page in a folder nobody looked in and opens it, and
    // the person, with no link, closes the tab they have read.
    let bar = |barred| {
        let here = here.relock();
        here.reach.inner.barred.store(barred, Ordering::Relaxed);
        here.reach.inner.bell.ring();
    };
    bar(true);
    found("the link is gone", || {
        let seen = here.relock().reach.computers().remove(0);
        (seen.standing != Standing::Connected).then_some(())
    });
    std::fs::create_dir_all(there.join("made/today")).unwrap();
    std::fs::write(there.join("made/today/Report.html"), "<p>Done</p>").unwrap();
    opens("made/today/Report.html");
    here.relock().columns.close_tab(0);
    assert!(here.relock().looks().is_empty());

    bar(false);
    both_show("the page waits on both", &["Report.html."]);

    // A page begun here is open there once it has got there.
    let begun = drive.join("Begun here.md");
    std::fs::write(&begun, "# Begun\n").unwrap();
    let begun = begun.canonicalize().unwrap();
    let opened = here
        .relock()
        .columns
        .open_from_outside(&begun, Opening::Front);
    opened.unwrap();
    both_show("it is open on both", &["Report.html.", "Begun here"]);
}

#[test]
fn a_computer_pairs_with_another_shows_its_session_and_is_kept_until_forgotten() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desk = OneTerminal::default();
    let link = Link::start(
        there.path(),
        Relays::None,
        "Desktop".to_owned(),
        desk.clone(),
    )
    .unwrap();
    let reach = Reach::open(here.path(), "Laptop".to_owned(), quiet());
    assert!(!reach.pair("not a pairing link"));
    assert!(reach.computers().is_empty());
    assert!(reach.pair(&local(&link.invite().unwrap())));

    // The other computer's name and sessions are listed here, and this one's name there.
    let seen = connected(&reach);
    assert_eq!(seen.name, "Desktop");
    assert_eq!(
        (seen.sessions[0].id.as_str(), seen.sessions[0].name.as_str()),
        ("s1", "Build")
    );
    assert_eq!(link.devices()[0].1, "Laptop");

    // A terminal here starts from the session's state, shows what it writes, and types there.
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();
    found("the terminal shows the session's state", || {
        terminal.transcript().contains("state").then_some(())
    });
    assert_eq!(*desk.fitted.relock(), ["s1 50x8"]);
    desk.writes(b", then more");
    found("the terminal shows new output", || {
        terminal
            .transcript()
            .contains("state, then more")
            .then_some(())
    });
    terminal.input(b"ls\r");
    found("what was typed arrived", || {
        desk.typed
            .relock()
            .contains(&"ls\r".to_owned())
            .then_some(())
    });

    // The pairing is kept: opened again, the computer is reached with no code.
    drop(reach);
    assert!(Reach::keeps_any(here.path()));
    let reach = Reach::open(here.path(), "Laptop".to_owned(), quiet());
    assert_eq!(connected(&reach).name, "Desktop");

    // Forgotten here, it is neither listed nor kept.
    reach.forget(&seen.key);
    assert!(reach.computers().is_empty() && !Reach::keeps_any(here.path()));
}

#[test]
fn a_computer_that_forgets_this_one_or_never_took_its_code_is_not_kept() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desk = OneTerminal::default();
    let link = Link::start(
        there.path(),
        Relays::None,
        "Desktop".to_owned(),
        desk.clone(),
    )
    .unwrap();
    let reach = Reach::open(here.path(), "Laptop".to_owned(), quiet());

    // A code the computer has taken off its screen pairs nobody.
    let stale = local(&link.invite().unwrap());
    link.withdraw_invite();
    assert!(reach.pair(&stale));
    found("the refused computer is unlisted and let go", || {
        (reach.computers().is_empty() && !Reach::keeps_any(here.path())).then_some(())
    });

    // Paired, then forgotten on the other computer: this one is turned away and lets go.
    assert!(reach.pair(&local(&link.invite().unwrap())));
    connected(&reach);
    let this = crate::remote::devices::parse_key_hex(&link.devices()[0].0).unwrap();
    link.forget(&this, &desk).unwrap();
    // It is unlisted first and let go of on disk just after, so both are waited for.
    found(
        "the computer that forgot this one is unlisted and let go",
        || (reach.computers().is_empty() && !Reach::keeps_any(here.path())).then_some(()),
    );
}

/// A stand-in for `ssh` that runs each line here as a sign-in on a machine whose home folder
/// is `home` would, where a "host" is a script that joins its input and output to `socket`,
/// or says it is older than asked while `old` is there.
#[cfg(unix)]
fn machine(folder: &Path, home: &Path) -> Ssh {
    crate::remote::install::tests::local_ssh(folder, home)
}

/// What stands for this computer's host and keeper, to copy there: the host joins a
/// connection to `socket`.
#[cfg(unix)]
fn programs_to_copy(folder: &Path, socket: &Path) -> PathBuf {
    let from = folder.join("from");
    std::fs::create_dir_all(&from).unwrap();
    let host = format!("#!/bin/sh\nexec nc -U '{}'\n", socket.display());
    std::fs::write(from.join("northroom-host"), host).unwrap();
    std::fs::write(from.join("northroom-keeper"), "#!/bin/sh\n").unwrap();
    from
}

#[cfg(unix)]
#[test]
fn a_machine_is_reached_through_ssh_with_no_pairing_once_the_host_is_there() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Short, as a socket's path must be.
    let socket = there.path().join("h.sock");
    let desk = OneTerminal::default();
    let link = Link::open(
        there.path(),
        Some(&socket),
        "Server".to_owned(),
        desk.clone(),
    )
    .unwrap();
    assert!(link.listens_here());
    let home = there.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let ssh = machine(here.path(), &home);
    let reach = Reach::open_with(here.path(), "Laptop".to_owned(), quiet(), ssh.clone());
    assert!(!reach.add_machine("-oProxyCommand=evil"));
    assert!(reach.add_machine("ada@rohan.lan"));

    // No host is there and this test's own folder has none to copy: it is out of reach, and
    // kept all the same, since a machine is often off when it is added.
    let away = found("the machine is out of reach", || {
        reach
            .computers()
            .into_iter()
            .find(|seen| seen.standing == Standing::OutOfReach && !seen.why.is_empty())
    });
    assert_eq!(away.name, "rohan");
    assert!(away.why.contains("could not be read"), "{}", away.why);
    assert!(Reach::keeps_any(here.path()));

    // With the host copied there, the next try is let in: no code, and no device is paired.
    let from = programs_to_copy(here.path(), &socket);
    crate::remote::install::install(&ssh, "ada@rohan.lan", Some(&from)).unwrap();
    let seen = connected(&reach);
    assert_eq!(seen.name, "rohan", "the person's own name for it stays");
    assert_eq!(seen.why, "");
    assert!(seen.ends);
    assert!(link.devices().is_empty());

    // Its session shows in a terminal here and takes what is typed, as a paired computer's.
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();
    found("the terminal shows the session's state", || {
        terminal.transcript().contains("state").then_some(())
    });
    terminal.input(b"ls\r");
    found("what was typed arrived", || {
        desk.typed
            .relock()
            .contains(&"ls\r".to_owned())
            .then_some(())
    });
    reach.end(&seen.key, "s1");
    found("the session was ended there", || {
        desk.ended.relock().contains(&"s1".to_owned()).then_some(())
    });

    // Kept by its target, it is reached again with nothing asked, and forgotten for good.
    drop(reach);
    let reach = Reach::open_with(here.path(), "Laptop".to_owned(), quiet(), ssh);
    assert_eq!(connected(&reach).key, seen.key);
    reach.forget(&seen.key);
    assert!(reach.computers().is_empty() && !Reach::keeps_any(here.path()));
}

/// The drive of `desk` over a link through SSH: that computer's folder, and this one's reach.
#[cfg(unix)]
fn with_drive(desk: &OneTerminal, events: Events) -> (tempfile::TempDir, Link, Reach, Seen) {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| {
        let path = folder.path().canonicalize().unwrap().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    };
    let socket = folder.path().join("h.sock");
    *desk.drive.relock() = Some(at("Work"));
    let link = Link::open(&at("there"), Some(&socket), "Desk".to_owned(), desk.clone()).unwrap();
    let ssh = machine(&at("here"), &at("home"));
    let from = programs_to_copy(&at("here"), &socket);
    crate::remote::install::install(&ssh, "ada@desk.lan", Some(&from)).unwrap();
    let reach = Reach::open_with(&at("here"), "Laptop".to_owned(), events, ssh);
    assert!(reach.add_machine("ada@desk.lan"));
    let seen = connected(&reach);
    (folder, link, reach, seen)
}

#[cfg(unix)]
#[test]
fn the_drive_of_a_computer_is_a_folder_here_and_what_changes_in_either_changes_in_both() {
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, quiet());
    let there = folder.path().join("Work");
    std::fs::write(there.join("Notes.md"), "# Notes\n").unwrap();
    assert!(seen.shows_drive);
    let copied = found("the file is listed", || {
        let (here, name) = reach.drive(&seen.key)?;
        (name == "Work" && here.join("Notes.md").exists()).then(|| here.join("Notes.md"))
    });
    // Only a stand-in, until it is asked for.
    assert!(std::fs::read(&copied).is_err());
    // The top of the drive was listed, and no other folder is in view.
    let drive = copied.parent().unwrap();
    assert_eq!(reach.unlisted(drive), None);
    std::fs::create_dir(there.join("Empty")).unwrap();
    let empty = drive.join("Empty");
    found("the folder is here", || empty.is_dir().then_some(()));
    assert_eq!(reach.unlisted(&empty), Some(Standing::Connecting));
    reach.view(&seen.key, vec![drive.to_owned(), empty.clone()], vec![]);
    found("it is known to be empty", || {
        reach.unlisted(&empty).is_none().then_some(())
    });
    assert_eq!(reach.unlisted(folder.path()), None, "this computer's own");
    assert!(reach.whole(&copied, WAIT));
    assert_eq!(std::fs::read(&copied).unwrap(), b"# Notes\n");
    assert_eq!(
        reach.here(&seen.key, &reach.there(&copied).unwrap()),
        Some(copied.clone())
    );

    std::fs::write(&copied, "# Edited on the laptop\n").unwrap();
    found("what was saved here is there", || {
        let now = std::fs::read(there.join("Notes.md")).ok()?;
        (now == b"# Edited on the laptop\n").then_some(())
    });
    std::fs::write(there.join("Notes.md"), "# By the agent there\n").unwrap();
    std::fs::create_dir(there.join("site")).unwrap();
    found("what the agent there did is here", || {
        let now = std::fs::read(&copied).ok()?;
        let made = copied.with_file_name("site").is_dir();
        (now == b"# By the agent there\n" && made).then_some(())
    });
    // A file of this computer's own is here already.
    assert!(reach.whole(folder.path(), Duration::ZERO));
}

/// A page here asks the database there, not a copy: a program that has it open keeps what it wrote
/// last in a log beside it, which a copy of the file lacks.
#[cfg(unix)]
#[test]
fn a_page_of_its_drive_shown_here_asks_the_databases_there() {
    use crate::sheets::database::Access;
    let told = Arc::new(AtomicBool::new(false));
    let tells = Arc::clone(&told);
    let events = Events {
        changed: Box::new(move || tells.store(true, Ordering::Relaxed)),
        ..quiet()
    };
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, events);
    let there = folder.path().canonicalize().unwrap().join("Work");
    let file = there.join("tasks.db");
    let writer = crate::sheets::sqlite::Connection::open(&file, Access::Creates, WAIT).unwrap();
    for sql in [
        "PRAGMA journal_mode = WAL",
        "CREATE TABLE tasks (name)",
        "INSERT INTO tasks VALUES ('Milk')",
    ] {
        assert!(writer.run(sql).is_ok(), "{sql}");
    }
    std::fs::write(there.join("Tasks.html"), "<h1>Tasks</h1>").unwrap();
    let shown = found("the page is listed", || {
        let page = reach.drive(&seen.key)?.0.join("Tasks.html");
        page.exists().then_some(page)
    });
    assert!(reach.page(&there.join("Tasks.html")).is_none(), "its own");

    let page = reach.page(&shown).unwrap();
    let ask = |sql: &str| {
        let call = serde_json::json!({ "file": "tasks.db", "run": [[sql, []]] }).to_string();
        let call: String = call.bytes().map(|byte| format!("%{byte:02X}")).collect();
        page.ask(&format!("nr://files/__nr/sql?q={call}")).unwrap()
    };
    assert!(ask("SELECT name FROM tasks").contains("Milk"));
    // What the page writes is there at once, and is no change it is told of.
    assert!(!ask("INSERT INTO tasks VALUES ('Bread')").contains("error"));
    assert!(ask("SELECT count(*) AS had FROM tasks").contains("\"had\":2"));
    std::thread::sleep(Duration::from_millis(500));
    assert!(!page.changed());

    told.store(false, Ordering::Relaxed);
    assert!(writer.run("INSERT INTO tasks VALUES ('Eggs')").is_ok());
    found("the page is told", || page.changed().then_some(()));
    assert!(told.load(Ordering::Relaxed), "the window looks at the page");
    assert!(ask("SELECT name FROM tasks").contains("Eggs"));
}

#[cfg(unix)]
#[test]
fn a_drive_looks_here_as_it_does_there_and_there_as_it_does_here() {
    use crate::columns::{DriveLook, KeptDock, Widget};
    use crate::window::widgets::{Background, Cells};
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, quiet());
    let there = folder.path().canonicalize().unwrap().join("Work");
    std::fs::create_dir(there.join("Widgets")).unwrap();
    let clock = there.join("Widgets/Clock.html");
    std::fs::write(&clock, "<p>12:00</p>").unwrap();
    let pinned = |path: PathBuf, x: u16| DriveLook {
        widgets: KeptDock {
            pages: vec![Widget {
                id: String::new(),
                path,
                cells: Cells::new(x, 0, 12, 8),
                background: Background::Solid,
            }],
            ..KeptDock::default()
        },
        icons: serde_json::from_str(r#"{"items":{"Widgets":"star"}}"#).unwrap(),
    };
    *desk.look.relock() = pinned(clock.clone(), 0);

    // Its drive has to be looked at first, and its file is asked for by its path there.
    let (drive, _) = found("its drive is here", || reach.drive(&seen.key));
    let here = found("the widget is pinned here", || {
        reach
            .look(&seen.key)
            .filter(|look| !look.widgets.pages.is_empty())
    });
    let clock_here = drive.join("Widgets/Clock.html");
    assert_eq!(here, pinned(clock_here.clone(), 0));
    assert!(clock_here.exists());

    reach.set_look(&seen.key, &pinned(clock_here.clone(), 24));
    found("it is moved there too", || {
        (*desk.look.relock() == pinned(clock.clone(), 24)).then_some(())
    });
    found("and stays where it was put here", || {
        (reach.look(&seen.key)? == pinned(clock_here.clone(), 24)).then_some(())
    });

    *desk.look.relock() = DriveLook::default();
    found("taken off there, it is off here", || {
        reach
            .look(&seen.key)?
            .widgets
            .pages
            .is_empty()
            .then_some(())
    });
}

#[cfg(unix)]
#[test]
fn both_computers_look_as_the_last_change_on_either_left_them() {
    let looks = tempfile::tempdir().unwrap();
    let kept_in = |name: &str| {
        let folder = looks.path().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Worn::kept_in(&folder)
    };
    let here = kept_in("here");
    let desk = OneTerminal::wearing(kept_in("there"));
    desk.worn.choose("nord", None);
    let events = Events {
        look: Box::new(here.clone()),
        ..quiet()
    };
    let (_folder, _link, reach, _) = with_drive(&desk, events);
    let is = |worn: &Worn, skin: &str| (worn.skin() == skin).then_some(());
    found("it looks here as it does there", || is(&here, "nord"));

    here.choose("ayu", None);
    reach.look_changed();
    found("what is chosen here shows there", || is(&desk.worn, "ayu"));
    desk.worn.choose("sage", None);
    found("and the other way round", || is(&here, "sage"));
}

#[cfg(unix)]
#[test]
fn its_drive_is_searched_there_and_what_is_found_opens_here() {
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, quiet());
    let there = folder.path().canonicalize().unwrap().join("Work");
    std::fs::create_dir_all(there.join("deep/er")).unwrap();
    std::fs::write(there.join("deep/er/Plan of the year.md"), "# 2027\n").unwrap();
    std::fs::write(there.join("deep/er/.env"), "KEY=1").unwrap();
    let (drive, _) = found("its drive is here", || reach.drive(&seen.key));

    let walk = found("it said where its drive is", || {
        reach.search(&seen.key, false)
    });
    let names = |needle: &str| -> Vec<String> {
        let best = walk.best(needle, 8).into_iter();
        best.map(|(_, one)| one.relative().to_string_lossy().into_owned())
            .collect()
    };
    found("the file is found in a folder never looked in", || {
        (names("plan") == ["deep/er/Plan of the year.md"]).then_some(())
    });
    found("another needle has its own answer", || {
        names("deep").contains(&"deep/er".to_owned()).then_some(())
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(names(".env").is_empty(), "names with a dot are not shown");

    found("the first is found again", || {
        (names("plan") == ["deep/er/Plan of the year.md"]).then_some(())
    });
    let plan = drive.join("deep/er/Plan of the year.md");
    assert!(!plan.exists());
    reach.place(&plan);
    assert!(plan.exists(), "at once, copied or not");
    assert!(reach.whole(&plan, WAIT));
    assert_eq!(std::fs::read(&plan).unwrap(), b"# 2027\n");
    // One that was not found is not made up.
    reach.place(&drive.join("deep/er/No such.md"));
    assert!(!drive.join("deep/er/No such.md").exists());
}

#[cfg(unix)]
#[test]
fn a_new_session_offers_that_computer_s_agents_and_what_they_open_opens_here() {
    use northroom_bridge::next::Next;
    let desk = OneTerminal::default();
    let model = serde_json::json!({ "configOptions": [{ "id": "model", "category": "model",
        "currentValue": "opus", "options": [{ "value": "opus" }, { "value": "fable" }] }] });
    let opens = Next {
        opens: model,
        ..Next::default()
    };
    *desk.offers.relock() = Starts {
        commands: vec!["claude".to_owned()],
        converses: vec!["claude".to_owned()],
        next: [("claude-acp".to_owned(), opens.kept())].into(),
    };
    let heard: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let hears = Arc::clone(&heard);
    let events = Events {
        opened: Box::new(move |_, path| hears.relock().push(path.to_owned())),
        ..quiet()
    };
    // Opened before this computer looked: it is not to open here.
    desk.opened.relock().push(PathBuf::from("/before.md"));
    let (folder, _link, reach, seen) = with_drive(&desk, events);
    let starts = found("it says what it can start", || reach.starts(&seen.key));
    assert_eq!(starts, *desk.offers.relock());

    reach.start_with(&seen.key, "claude-acp", "model", "fable");
    let is_set = |starts: &Starts| {
        let next = Next::of(&starts.next["claude-acp"]);
        next.opens["configOptions"][0]["currentValue"] == "fable"
    };
    assert!(is_set(&reach.starts(&seen.key).unwrap()), "at once here");
    found("and there", || is_set(&desk.offers.relock()).then_some(()));

    let (drive, _) = found("its drive is here", || reach.drive(&seen.key));
    let there = folder.path().canonicalize().unwrap().join("Work");
    // In a folder this computer never looked in, and made just now.
    std::fs::create_dir_all(there.join("made/today")).unwrap();
    std::fs::write(there.join("made/today/Report.md"), "# Done\n").unwrap();
    let report = there.join("made/today/Report.md");
    desk.opened.relock().push(report);
    found("what its agent opened opens here", || {
        let heard = heard.relock();
        (*heard == [drive.join("made/today/Report.md")]).then_some(())
    });
    assert!(drive.join("made/today/Report.md").exists());
}

#[cfg(unix)]
#[test]
fn what_an_agent_there_opens_before_its_drive_is_listed_opens_once_it_is() {
    let desk = OneTerminal::default();
    let heard: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let hears = Arc::clone(&heard);
    let events = Events {
        opened: Box::new(move |_, path| hears.relock().push(path.to_owned())),
        ..quiet()
    };
    let slow = Arc::clone(&desk.lists_slowly);
    let held = slow.relock();
    let (folder, _link, reach, seen) = with_drive(&desk, events);
    // It says this once its drive is asked for: what is opened from then on is told.
    found("it says what it can start", || reach.starts(&seen.key));
    let there = folder.path().canonicalize().unwrap().join("Work");
    std::fs::write(there.join("Report.md"), "# Done\n").unwrap();
    desk.opened.relock().push(there.join("Report.md"));
    std::thread::sleep(Duration::from_millis(700));
    let searched = reach.search(&seen.key, false).is_some();
    let early = heard.relock().clone();
    drop(held);
    assert!(!searched && early.is_empty(), "its drive has no place yet");
    let (drive, _) = reach.drive(&seen.key).unwrap();
    found("it opens here", || {
        (*heard.relock() == [drive.join("Report.md")]).then_some(())
    });
    assert!(drive.join("Report.md").exists());
}

#[cfg(unix)]
#[test]
fn what_a_session_there_names_opens_here_and_what_is_dropped_on_it_is_read_there() {
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, quiet());
    let there = folder.path().canonicalize().unwrap().join("Work");
    for name in ["src/deep", "shots"] {
        std::fs::create_dir_all(there.join(name)).unwrap();
    }
    for (name, words) in [
        ("src/deep/a.rs", "fn a() {}"),
        ("src/Cargo.toml", "[package]"),
        ("shots/One.png", "png"),
    ] {
        std::fs::write(there.join(name), words).unwrap();
    }
    let outside = folder.path().canonicalize().unwrap().join("beside.log");
    std::fs::write(&outside, "said").unwrap();
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();
    let (drive, _) = found("its drive is here", || reach.drive(&seen.key));
    let started_in = found("that computer said where its drive is", || {
        terminal.started_in()
    });
    assert_eq!(started_in, drive.join("src"));

    // A file by its path from the session's folder, by one from its person's own folder, and by
    // its whole path: each is asked for, and here as a stand-in once that computer said it is.
    for (word, here) in [
        ("deep/a.rs:12", drive.join("src/deep/a.rs")),
        ("~/shots", drive.join("shots")),
        ("~/shots/One.png", drive.join("shots/One.png")),
    ] {
        let named = found(word, || terminal.named(word));
        assert_eq!(named, here);
    }
    let beside = found("a file beside the drive", || {
        terminal.named(outside.to_str().unwrap())
    });
    assert!(!beside.starts_with(&drive));
    assert!(reach.whole(&beside, WAIT));
    assert_eq!(std::fs::read(&beside).unwrap(), b"said");
    assert_eq!(terminal.named("gone.rs"), None);
    // The folders it is in were there already: none is made there again.
    assert!(reach.stands_in(&drive.join("src/deep/a.rs")));

    // Read at once, one that is not here yet is on its way.
    let files = terminal.files();
    let picture = there.join("shots/One.png");
    assert!(files.read(&picture).is_err());
    let read = found("it came", || files.read(&picture).ok());
    assert_eq!(std::fs::read(read).unwrap(), b"png");

    // Its own is only named there; one of this computer's is brought first.
    let own = drive.join("shots/One.png");
    let mine = folder.path().join("here/My notes.md");
    std::fs::write(&mine, "mine").unwrap();
    terminal.refer(&[own, mine]);
    let typed = format!("{}/shots/One.png /there/My\\ notes.md ", there.display());
    found("the program there is given both", || {
        desk.typed.relock().contains(&typed).then_some(())
    });
    assert_eq!(
        *desk.brought.relock(),
        [("My notes.md".to_owned(), b"mine".to_vec())]
    );

    // How its work is checked is looked for there.
    let (told, checks) = std::sync::mpsc::channel();
    let far = files.far().unwrap();
    far.checks(Box::new(move |checks| told.send(checks).unwrap()));
    let checks = checks.recv_timeout(WAIT).unwrap().unwrap();
    assert_eq!(checks.tests.as_deref(), Some("cargo test"));
}

#[cfg(unix)]
#[test]
fn a_session_started_there_is_heard_of_once_by_what_was_asked() {
    let desk = OneTerminal::default();
    *desk.starts.relock() = Some("session-7".to_owned());
    let heard: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let hears = Arc::clone(&heard);
    let events = Events {
        started: Box::new(move |_, token, session| {
            let heard = (token.to_owned(), session.to_owned());
            hears.relock().push(heard);
        }),
        ..quiet()
    };
    let (_folder, _link, reach, seen) = with_drive(&desk, events);
    let (here, _) = found("the drive is known", || {
        let (here, name) = reach.drive(&seen.key)?;
        (name == "Work").then_some((here, name))
    });
    let token = reach.start(&seen.key, &here, Some("claude")).unwrap();
    found("it started", || (!heard.relock().is_empty()).then_some(()));
    assert_eq!(*heard.relock(), [(token, "session-7".to_owned())]);
    let started = desk.started_in.relock().clone();
    assert_eq!(started.len(), 1);
    assert!(started[0].ends_with("/Work claude"), "{started:?}");
}

/// Events that keep what failed.
#[cfg(unix)]
fn failing() -> (Arc<Mutex<Vec<Failed>>>, Events) {
    let heard: Arc<Mutex<Vec<Failed>>> = Arc::default();
    let hears = Arc::clone(&heard);
    let events = Events {
        failed: Box::new(move |failed| hears.relock().push(failed)),
        ..quiet()
    };
    (heard, events)
}

#[cfg(unix)]
#[test]
fn a_message_is_said_there_with_its_files_or_comes_back() {
    let desk = OneTerminal::default();
    let logs = tempfile::tempdir().unwrap();
    *desk.logged.relock() = Some(logs.path().to_owned());
    let (failed, events) = failing();
    let (folder, _link, reach, seen) = with_drive(&desk, events);
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();
    let say = |file: &Path| Order::Say {
        text: "look".to_owned(),
        files: vec![file.to_str().unwrap().to_owned()],
    };
    let hidden = folder.path().join("here/.env");
    std::fs::write(&hidden, "A=1").unwrap();
    assert!(terminal.order(&say(&hidden)));
    found("it is said there", || {
        (*desk.ordered.relock() == [say(Path::new("/there/.env"))]).then_some(())
    });

    // One that can't be sent is not taken from its box.
    let dropped = folder.path().join("here");
    assert!(!terminal.order(&say(&dropped)));
    let computer = seen.name.clone();
    let file = Failed::File {
        computer: computer.clone(),
        file: dropped,
    };
    assert_eq!(std::mem::take(&mut *failed.relock()), [file]);

    // One that computer does not take brings the message back.
    let long = folder.path().join("here").join("n".repeat(250));
    std::fs::write(&long, "x").unwrap();
    assert!(terminal.order(&say(&long)));
    found("it comes back", || {
        (!failed.relock().is_empty()).then_some(())
    });
    let message = Failed::Message {
        computer,
        session: Some((seen.key.clone(), "s1".to_owned())),
        words: "look".to_owned(),
        files: vec![long.clone()],
        refused: Some(long),
    };
    assert_eq!(*failed.relock(), [message]);
    assert_eq!(desk.ordered.relock().len(), 1);
}

#[cfg(unix)]
#[test]
fn a_session_or_a_change_that_computer_refuses_is_told_of() {
    let desk = OneTerminal::default();
    "It is protected.".clone_into(&mut desk.refuses.relock());
    let (failed, events) = failing();
    let (folder, _link, reach, seen) = with_drive(&desk, events);
    std::fs::write(folder.path().join("Work/Notes.md"), "# Notes").unwrap();
    let notes = found("the file is listed", || {
        let notes = reach.drive(&seen.key)?.0.join("Notes.md");
        notes.exists().then_some(notes)
    });
    let token = reach.start(&seen.key, notes.parent().unwrap(), Some("claude"));
    let told = |what: &str| found(what, || failed.relock().pop());
    let start = Failed::Start {
        computer: seen.name.clone(),
        token: token.unwrap(),
    };
    assert_eq!(told("no session started"), start);
    reach.trash(&notes).unwrap();
    let why = "It is protected.".to_owned();
    assert_eq!(told("it was not put in the trash"), Failed::Change { why });
}

#[cfg(unix)]
#[test]
fn an_early_answer_to_a_start_waits_until_it_is_known_what_was_asked() {
    let desk = OneTerminal::default();
    let (_folder, _link, reach, seen) = with_drive(&desk, quiet());
    let linked = reach.inner.linked(&seen.key).unwrap();
    std::thread::scope(|scope| {
        // Nothing can be asked while this is held: the start is stopped as it asks.
        let held = linked.sending.relock();
        let start = scope.spawn(|| reach.start(&seen.key, Path::new("/"), None));
        let waits = || linked.starting.try_lock().is_err().then_some(());
        found("who hears the answer waits", waits);
        drop(held);
        assert!(start.join().unwrap().is_some());
    });
}

#[cfg(unix)]
#[test]
fn what_is_picked_while_a_computer_is_out_of_reach_is_said_once_it_is_back() {
    use northroom_bridge::next::Next;
    let desk = OneTerminal::default();
    let model = serde_json::json!({ "configOptions": [{ "id": "model", "category": "model",
        "currentValue": "opus", "options": [{ "value": "opus" }, { "value": "fable" }] }] });
    let opens = Next {
        opens: model,
        ..Next::default()
    };
    desk.offers.relock().next = [("claude-acp".to_owned(), opens.kept())].into();
    let (folder, link, reach, seen) = with_drive(&desk, quiet());
    found("it says what it can start", || reach.starts(&seen.key));
    drop(link);
    found("it is out of reach", || {
        let standing = reach.computers()[0].standing;
        (standing != Standing::Connected).then_some(())
    });
    reach.start_with(&seen.key, "claude-acp", "model", "fable");
    let at = folder.path().canonicalize().unwrap().join("there");
    let socket = folder.path().join("h.sock");
    let _link = found("it serves again", || {
        let link = Link::open(&at, Some(&socket), "Desk".to_owned(), desk.clone()).unwrap();
        link.listens_here().then_some(link)
    });
    found("it is told", || {
        let next = Next::of(&desk.offers.relock().next["claude-acp"]);
        (next.opens["configOptions"][0]["currentValue"] == "fable").then_some(())
    });
}

#[cfg(unix)]
#[test]
fn another_folder_chosen_there_as_the_drive_shows_here() {
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, quiet());
    let listed = |name: &str| {
        let (drive, called) = reach.drive(&seen.key)?;
        (drive.join("Plan.md").exists() && called == name).then_some(drive)
    };
    std::fs::write(folder.path().join("Work/Plan.md"), "work").unwrap();
    found("the drive is listed", || listed("Work"));
    // It holds the same, and is another folder all the same.
    let other = folder.path().canonicalize().unwrap().join("Films");
    std::fs::create_dir(&other).unwrap();
    std::fs::rename(folder.path().join("Work/Plan.md"), other.join("Plan.md")).unwrap();
    *desk.drive.relock() = Some(other.clone());
    let drive = found("the other is", || listed("Films"));
    std::fs::write(other.join("New.md"), "new").unwrap();
    found("and followed", || {
        drive.join("New.md").exists().then_some(())
    });
}

#[cfg(unix)]
#[test]
fn a_listing_in_parts_is_taken_once_it_is_whole() {
    let desk = OneTerminal::default();
    let (folder, _link, reach, seen) = with_drive(&desk, quiet());
    let (drive, _) = found("its drive is known", || {
        reach.drive(&seen.key).filter(|(_, name)| name == "Work")
    });
    let data = crate::remote::logs::packed(br#"[{"name":"Long.md","size":4,"changed":5}]"#);
    let at = folder.path().canonicalize().unwrap().join("Work");
    let linked = reach.inner.linked(&seen.key).unwrap();
    let (first, rest) = data.split_at(data.len() / 2);
    for (part, more) in [(first, true), (rest, false)] {
        assert!(!drive.join("Long.md").exists());
        let told = serde_json::json!({ "type": "listing", "folder": "", "at": at, "data": part,
            "more": more });
        reach.inner.told(&linked, told.to_string().as_bytes());
    }
    found("it is here", || {
        drive.join("Long.md").exists().then_some(())
    });
}

/// A socket in front of another, which cuts every connection through it when told to: a link
/// that goes with whatever was on its way.
#[cfg(unix)]
struct Cuts {
    at: PathBuf,
    open: Arc<Mutex<Vec<std::os::unix::net::UnixStream>>>,
}

#[cfg(unix)]
impl Cuts {
    fn before(socket: &Path) -> Self {
        use std::os::unix::net::{UnixListener, UnixStream};
        let at = socket.with_file_name("c.sock");
        let listener = UnixListener::bind(&at).unwrap();
        let open: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
        let (socket, opened) = (socket.to_owned(), Arc::clone(&open));
        std::thread::spawn(move || {
            for near in listener.incoming() {
                let (Ok(near), Ok(far)) = (near, UnixStream::connect(&socket)) else {
                    return;
                };
                for (from, to) in [(&near, &far), (&far, &near)] {
                    let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(std::net::Shutdown::Both);
                    });
                }
                opened.relock().extend([near, far]);
            }
        });
        Self { at, open }
    }

    fn any_open(&self) -> bool {
        !self.open.relock().is_empty()
    }

    fn cut(&self) {
        for socket in self.open.relock().drain(..) {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// What the person would see of a conversation: what was said and done in it, as read from its
/// log in the folder `keeps_in`.
#[cfg(unix)]
fn read_in(keeps_in: &Path) -> Vec<crate::sessions::history::Part> {
    let mut reading = crate::sessions::history::Reading::bridged(keeps_in, "c1").unwrap();
    reading.catch_up();
    reading.log().parts().to_vec()
}

#[cfg(unix)]
#[test]
fn a_conversation_there_loses_and_repeats_nothing_over_a_link_cut_a_hundred_times() {
    use std::io::Write;
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let socket = there.path().join("h.sock");
    let desk = OneTerminal::default();
    let keeps_in = there.path().join("agents");
    let log = northroom_bridge::log::file(&keeps_in, "c1");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, "").unwrap();
    *desk.logged.relock() = Some(keeps_in.clone());
    let name = "Desktop".to_owned();
    let _link = Link::open(there.path(), Some(&socket), name, desk.clone()).unwrap();
    let cuts = Cuts::before(&socket);
    let ssh = machine(here.path(), there.path());
    let from = programs_to_copy(here.path(), &cuts.at);
    crate::remote::install::install(&ssh, "ada@desk.lan", Some(&from)).unwrap();
    let reach = Reach::open_with(here.path(), "Laptop".to_owned(), quiet(), ssh);
    assert!(reach.add_machine("ada@desk.lan"));
    let seen = connected(&reach);
    let terminal = reach.show(&seen.key, "s1", view(), palette()).unwrap();
    let drawn = found("the session is drawn as a conversation", || {
        terminal.drawn()
    });
    assert_eq!(
        (drawn.agent, drawn.conversation.as_str()),
        (Agent::Claude, "c1")
    );

    // The agent answers in small pieces all the while, as one does.
    let over = Arc::new(AtomicBool::new(false));
    let (writing, ended) = (log.clone(), Arc::clone(&over));
    let agent = std::thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(writing)
            .unwrap();
        let mut said = 0;
        while !ended.load(Ordering::Relaxed) || said < 500 {
            let piece = serde_json::json!({ "got": { "jsonrpc": "2.0", "method": "session/update",
                "params": { "sessionId": "a", "update": { "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": format!("word {said} ") } } } } });
            writeln!(file, "{piece}").unwrap();
            said += 1;
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let picture = here.path().join("Screen.png");
    std::fs::write(&picture, vec![7; 200_000]).unwrap();
    let mut given = Vec::new();
    for round in 0..100u64 {
        let files = match round % 10 {
            3 => vec![picture.to_string_lossy().into_owned()],
            _ => Vec::new(),
        };
        let text = format!("order {round}");
        let order = Order::Say { text, files };
        // What was said stays in its box while that computer can't be told, and is said again.
        found("the link is back and takes an order", || {
            terminal.order(&order).then_some(())
        });
        given.push(order);
        // At another moment each time: with the order, its answer, a file or a piece of the
        // log on the way.
        found("a link is open to be cut", || cuts.any_open().then_some(()));
        std::thread::sleep(Duration::from_micros((round * 977) % 6000));
        cuts.cut();
    }
    found("every order was done", || {
        (desk.ordered.relock().len() >= 100).then_some(())
    });
    over.store(true, Ordering::Relaxed);
    agent.join().unwrap();
    let copy = northroom_bridge::log::file(&drawn.keeps_in, "c1");
    found("the whole log is here", || {
        (std::fs::read(&copy).ok()? == std::fs::read(&log).unwrap()).then_some(())
    });
    std::thread::sleep(Duration::from_millis(100));
    let there_now: Vec<Order> = desk.ordered.relock().clone();
    let as_there = |order: &Order| match order {
        Order::Say { text, files } => Order::Say {
            text: text.clone(),
            files: files
                .iter()
                .map(|_| "/there/Screen.png".to_owned())
                .collect(),
        },
        other => other.clone(),
    };
    assert_eq!(there_now, given.iter().map(as_there).collect::<Vec<_>>());
    let brought = desk.brought.relock();
    assert!(brought
        .iter()
        .all(|(name, bytes)| name == "Screen.png" && bytes.len() == 200_000));
    drop(brought);
    let parts = read_in(&keeps_in);
    assert!(!parts.is_empty());
    assert_eq!(read_in(&drawn.keeps_in), parts);

    // Forgotten, that computer's conversations are not kept here.
    reach.forget(&seen.key);
    assert!(!drawn.keeps_in.exists());
}

#[test]
fn a_wait_for_the_next_try_ends_when_the_networks_change_even_if_they_did_during_the_last() {
    let bell = Arc::new(Bell::default());
    let before = bell.rung();
    bell.ring();
    let asked = std::time::Instant::now();
    bell.wait(before, WAIT);
    let rings = Arc::clone(&bell);
    let ringing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        rings.ring();
    });
    bell.wait(bell.rung(), WAIT);
    assert!(asked.elapsed() < WAIT / 2);
    ringing.join().unwrap();
    bell.wait(bell.rung(), Duration::from_millis(1));
}

#[test]
fn a_link_that_did_not_look_up_for_a_while_was_asleep() {
    let start = SystemTime::now();
    let mut awake = Awake::since(start);
    let at = |seconds: u64| start + Duration::from_secs(seconds);
    assert!(!awake.slept(at(1)));
    assert!(awake.slept(at(60)));
    assert!(!awake.slept(at(61)));
    // The clock was set back.
    assert!(!awake.slept(start));
}

#[test]
fn a_try_from_before_the_networks_changed_is_made_anew() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desk = OneTerminal::default();
    let named = "Desktop".to_owned();
    let link = Link::start(there.path(), Relays::None, named, desk).unwrap();
    // Nobody answers at the address it is told, as before there is a network.
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    silent.set_read_timeout(Some(WAIT)).unwrap();
    let mut invite = Invite::parse(&link.invite().unwrap()).unwrap();
    invite.direct = vec![silent.local_addr().unwrap()];
    let reach = Reach::open(here.path(), "Laptop".to_owned(), quiet());
    assert!(reach.pair(&invite.link()));
    let mut packet = [0; 2048];
    let (_, first) = silent.recv_from(&mut packet).unwrap();
    reach.inner.bell.ring();
    let rung = Instant::now();
    while silent.recv_from(&mut packet).unwrap().1 == first {
        assert!(rung.elapsed() < WAIT / 4, "it goes on with the first try");
    }
}
