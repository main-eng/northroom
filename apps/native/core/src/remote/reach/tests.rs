use super::*;
use crate::remote::run::tests::OneTerminal;
use crate::remote::run::Link;
use std::net::SocketAddr;
use std::time::Instant;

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
        started: Box::new(|_, _| {}),
        fetched: Box::new(|_| {}),
    }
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
            .find(|seen| seen.standing == Standing::OutOfReach)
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

    // Its drive is one closed row, which opens to what it holds, folder by folder.
    let drawn = |wanted: &[&str]| {
        found(&format!("the drive's rows are {wanted:?}"), || {
            let seen = reach.computers().into_iter().next()?;
            let rows: Vec<String> = seen
                .files
                .iter()
                .map(|row| format!("{}{}", "  ".repeat(row.depth as usize), row.name))
                .collect();
            (rows == wanted).then_some(())
        });
    };
    drawn(&["Work"]);
    reach.toggle_folder(&seen.key, "");
    drawn(&["Work", "  site", "  Notes"]);
    reach.toggle_folder(&seen.key, "f1");
    drawn(&["Work", "  site", "    index.html", "  Notes"]);
    reach.toggle_folder(&seen.key, "f1");
    drawn(&["Work", "  site", "  Notes"]);

    // A session starts in a folder there, and a file is copied here whole, piece by piece.
    assert!(seen.starts_in);
    reach.start(&seen.key, Some("f1"));
    found("the session was started in the folder", || {
        desk.started_in
            .relock()
            .contains(&"f1".to_owned())
            .then_some(())
    });
    let copies = here.path().join("rohan");
    assert!(
        !reach.fetch(&seen.key, "f1", &copies),
        "a folder is no file"
    );
    assert!(reach.fetch(&seen.key, "n1", &copies));
    let copied = found("the page was copied here", || {
        std::fs::read_to_string(copies.join("Notes.md")).ok()
    });
    assert_eq!(copied, "# Notes of the far machine\n");
    assert!(!copies.join(".Notes.md.part").exists());
    // A file that can't be read there is named, and leaves nothing here.
    reach.toggle_folder(&seen.key, "f1");
    drawn(&["Work", "  site", "    index.html", "  Notes"]);
    assert!(reach.fetch(&seen.key, "h1", &copies));
    found("the file is named as not copied", || {
        let seen = reach.computers().into_iter().next()?;
        (seen.not_copied == "index.html").then_some(())
    });
    // It would have gone under the folder it is in there.
    assert_eq!(std::fs::read_dir(copies.join("site")).unwrap().count(), 0);

    // The copy is that file from now on: saved here it is written there, and written there
    // it is copied here again.
    let copy = copies.join("Notes.md");
    std::fs::write(&copy, "# Edited on the laptop\n").unwrap();
    found("the copy saved here was written there", || {
        (desk.page() == b"# Edited on the laptop\n").then_some(())
    });
    desk.rewrite(b"# Rewritten by the agent there\n");
    found("the file written there was copied here again", || {
        let here = std::fs::read_to_string(&copy).ok()?;
        (here == "# Rewritten by the agent there\n").then_some(())
    });
    assert_eq!(
        desk.page.relock().1,
        2,
        "what was copied here was not sent back"
    );
    // Changed on both sides, neither is touched, and the file is named until the person
    // takes that computer's by choosing it.
    std::thread::sleep(SETTLES_IN);
    desk.rewrite(b"# There\n");
    std::fs::write(&copy, "# Here, and longer\n").unwrap();
    found("the file is named as changed on both sides", || {
        let seen = reach.computers().into_iter().next()?;
        (seen.both_changed == ["Notes.md"]).then_some(())
    });
    assert_eq!(
        std::fs::read_to_string(&copy).unwrap(),
        "# Here, and longer\n"
    );
    assert_eq!(desk.page(), b"# There\n");
    assert!(reach.fetch(&seen.key, "n1", &copies));
    found("that computer's was taken", || {
        let seen = reach.computers().into_iter().next()?;
        let here = std::fs::read_to_string(&copy).ok()?;
        (here == "# There\n" && seen.both_changed.is_empty()).then_some(())
    });

    // Kept by its target, it is reached again with nothing asked, and forgotten for good.
    drop(reach);
    let reach = Reach::open_with(here.path(), "Laptop".to_owned(), quiet(), ssh);
    assert_eq!(connected(&reach).key, seen.key);
    reach.forget(&seen.key);
    assert!(reach.computers().is_empty() && !Reach::keeps_any(here.path()));
}
