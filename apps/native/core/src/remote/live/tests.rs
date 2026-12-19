use super::*;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// A drive with a page at its top, a page in a subfolder, a file beside the drive and a long
/// film, and a live page of the top page.
struct Drive {
    _folder: tempfile::TempDir,
    top: PathBuf,
    pages: Live,
    live: String,
}

fn drive() -> Drive {
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().join("drive");
    std::fs::create_dir_all(top.join("Tasks")).unwrap();
    std::fs::write(
        top.join("Apps.html"),
        "<iframe src='Tasks/To do.html'></iframe>",
    )
    .unwrap();
    std::fs::write(top.join("Tasks/To do.html"), "<p>Milk</p>").unwrap();
    std::fs::write(folder.path().join("secret.txt"), "not the page's").unwrap();
    let film: Vec<u8> = (0..PIECE_BYTES * 2 + 10)
        .map(|at| (at % 251) as u8)
        .collect();
    std::fs::write(top.join("film.mp4"), film).unwrap();
    let mut pages = Live::default();
    let Tell::Live { live, .. } = pages.open("apps".to_owned(), &top.join("Apps.html")) else {
        panic!("not a live page");
    };
    Drive {
        _folder: folder,
        top,
        pages,
        live,
    }
}

/// The status, headers, from, size and bytes a `fetched` says.
type Said = (
    Option<u16>,
    BTreeMap<&'static str, String>,
    u64,
    u64,
    Vec<u8>,
);

fn said(told: Tell) -> Said {
    let Tell::Fetched {
        status,
        headers,
        from,
        size,
        data,
        ..
    } = told
    else {
        panic!("not an answer: {told:?}");
    };
    let bytes = crate::remote::bytes::read(&data).expect("base64");
    (status, headers, from, size, bytes)
}

/// What live page `live` of `pages` answers request `request` for `url` with, given its `Range`
/// header `range`, as a thread apart from the link answers it.
fn fetched(pages: &Live, live: &str, request: u64, url: &str, range: Option<&str>) -> Tell {
    pages
        .fetch(live, request, url.to_owned(), range.map(str::to_owned))
        .answer()
}

/// The piece from byte `from` of the body request `request` of live page `live` began.
fn next_piece(pages: &Live, live: &str, request: u64, from: u64) -> Tell {
    pages.more(live, request, from).answer()
}

fn touch(file: &Path, seconds_later: u64) {
    std::fs::File::options()
        .write(true)
        .open(file)
        .and_then(|handle| {
            handle.set_modified(SystemTime::now() + Duration::from_secs(seconds_later))
        })
        .unwrap();
}

/// A database query as `window.__nr.sql` sends it.
fn sql(file: &str, run: &str) -> String {
    let call = format!(r#"{{"file":"{file}","run":{run}}}"#);
    let mut query = String::new();
    for byte in call.bytes() {
        if byte.is_ascii_alphanumeric() {
            query.push(byte as char);
        } else {
            query.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("nr://files/__nr/sql?q={query}")
}

#[test]
fn a_live_page_comes_with_the_rules_its_web_view_follows() {
    let folder = tempfile::tempdir().unwrap();
    let page = folder.path().join("index.html");
    std::fs::write(&page, "<p>hi</p>").unwrap();
    let told = Live::default().open("f1".to_owned(), &page);
    let Tell::Live {
        file,
        live,
        entry,
        scripts,
        rules,
        schemes,
        web,
        told,
    } = told
    else {
        panic!("not a live page");
    };
    assert_eq!(file, "f1");
    assert!(live.starts_with('l') && live.len() > 1, "named {live}");
    assert_eq!(entry, "nr://files/index.html");
    assert_eq!(scripts, [host::NO_PEERS, host::PAGE_SCRIPT]);
    assert_eq!(rules.list, host::BLOCK_RULES);
    assert_eq!(schemes, ["nr", "about", "data", "blob"]);
    assert!(web.video && !web.sound && !web.windows && !web.fullscreen && !web.airplay);
    assert_eq!(told, host::DATA_CHANGED_CALL);
}

#[test]
fn a_page_reads_its_folder_and_below_and_nothing_beside_it() {
    let drive = drive();
    let live = drive.live.clone();
    let (status, headers, _, _, bytes) = said(fetched(
        &drive.pages,
        &live,
        1,
        "nr://files/Tasks/To%20do.html",
        None,
    ));
    assert_eq!(status, Some(200));
    assert_eq!(headers["Content-Type"], "text/html; charset=utf-8");
    assert!(String::from_utf8(bytes).unwrap().contains("<p>Milk</p>"));
    for outside in ["nr://files/../secret.txt", "nr://files/%2E%2E/secret.txt"] {
        let (status, _, _, size, _) = said(fetched(&drive.pages, &live, 2, outside, None));
        assert!(matches!(status, Some(403 | 404)), "{outside}: {status:?}");
        assert_eq!(size, 0);
    }
}

#[test]
fn a_page_asks_a_database_of_its_folder_and_hears_of_changes_others_make() {
    let mut drive = drive();
    let live = drive.live.clone();
    let made = sql(
        "/tasks.db",
        r#"[["create table tasks (title text)",[]],["insert into tasks values (?)",["Milk"]]]"#,
    );
    let (status, _, _, _, _) = said(fetched(&drive.pages, &live, 1, &made, None));
    assert_eq!(status, Some(200));
    let asked = sql("/tasks.db", r#"[["select title from tasks",[]]]"#);
    let (_, headers, _, _, bytes) = said(fetched(&drive.pages, &live, 2, &asked, None));
    assert_eq!(headers["Content-Type"], "application/json; charset=utf-8");
    let answer = String::from_utf8(bytes).unwrap();
    assert!(answer.contains(r#""title":"Milk""#), "{answer}");
    // The page's own writes are not news to it.
    assert!(drive.pages.changes().is_empty());
    // Another page's are, and that page is not told of its own.
    let page = drive.top.join("Apps.html");
    let Tell::Live { live: other, .. } = drive.pages.open("apps".to_owned(), &page) else {
        panic!("not a live page");
    };
    let insert = sql(
        "/tasks.db",
        r#"[["insert into tasks values (?)",["Eggs"]]]"#,
    );
    let (status, _, _, _, _) = said(fetched(&drive.pages, &other, 1, &insert, None));
    assert_eq!(status, Some(200));
    assert_eq!(
        drive.pages.changes(),
        [Tell::LiveChanged {
            live: live.clone(),
            reload: false
        }]
    );
    assert!(drive.pages.changes().is_empty(), "told once");
}

/// The window watches the folders its own pages read and ask, which redraws it whenever one
/// changes and lasts until the window's last page closes. A device's page looks at its files
/// and databases itself (`changes`), so it adds none: one that did kept a folder watched long
/// after the phone had gone.
#[test]
fn a_device_s_page_adds_no_folder_to_the_window_s_watch() {
    let mut drive = drive();
    let live = drive.live.clone();
    let made = sql("/tasks.db", r#"[["create table tasks (title text)",[]]]"#);
    let (status, _, _, _, _) = said(fetched(&drive.pages, &live, 1, &made, None));
    assert_eq!(status, Some(200));
    assert!(drive.top.join("tasks.db").is_file());
    let watched = crate::page::watch::folders();
    assert!(
        !watched.iter().any(|folder| folder.starts_with(&drive.top)),
        "{watched:?}"
    );
    // It still hears of a change another makes, by looking.
    let insert = sql(
        "/tasks.db",
        r#"[["insert into tasks values (?)",["Milk"]]]"#,
    );
    let mut other = Live::default();
    let Tell::Live { live: second, .. } =
        other.open("apps".to_owned(), &drive.top.join("Apps.html"))
    else {
        panic!("not a live page");
    };
    said(fetched(&other, &second, 1, &insert, None));
    assert_eq!(
        drive.pages.changes(),
        [Tell::LiveChanged {
            live,
            reload: false
        }]
    );
}

#[test]
fn a_page_loads_again_when_it_or_a_file_it_read_changes() {
    let mut drive = drive();
    let live = drive.live.clone();
    fetched(
        &drive.pages,
        &live,
        1,
        "nr://files/Tasks/To%20do.html",
        None,
    );
    assert!(drive.pages.changes().is_empty());
    touch(&drive.top.join("Tasks/To do.html"), 5);
    assert_eq!(
        drive.pages.changes(),
        [Tell::LiveChanged {
            live: live.clone(),
            reload: true
        }]
    );
    assert!(drive.pages.changes().is_empty(), "told once");
    touch(&drive.top.join("Apps.html"), 10);
    assert_eq!(drive.pages.changes().len(), 1);
}

#[test]
fn a_body_longer_than_a_piece_comes_a_piece_at_a_time_and_is_let_go_after_its_last() {
    let drive = drive();
    let live = drive.live.clone();
    let film = std::fs::read(drive.top.join("film.mp4")).unwrap();
    let (status, headers, from, size, mut bytes) =
        said(fetched(&drive.pages, &live, 7, "nr://files/film.mp4", None));
    assert_eq!((status, from, size), (Some(200), 0, film.len() as u64));
    assert_eq!(headers["Content-Type"], "video/mp4");
    assert_eq!(bytes.len() as u64, PIECE_BYTES);
    while (bytes.len() as u64) < size {
        let (status, headers, from, _, more) =
            said(next_piece(&drive.pages, &live, 7, bytes.len() as u64));
        assert_eq!((status, from), (None, bytes.len() as u64));
        assert!(headers.is_empty(), "headers come once");
        bytes.extend(more);
    }
    assert_eq!(bytes, film);
    let (status, _, _, _, _) = said(next_piece(&drive.pages, &live, 7, 0));
    assert_eq!(status, Some(GONE), "let go after its last piece");
}

#[test]
fn a_range_is_answered_with_that_part() {
    let drive = drive();
    let live = drive.live.clone();
    let film = std::fs::read(drive.top.join("film.mp4")).unwrap();
    let (status, headers, _, size, bytes) = said(fetched(
        &drive.pages,
        &live,
        1,
        "nr://files/film.mp4",
        Some("bytes=100-199"),
    ));
    assert_eq!((status, size), (Some(206), 100));
    assert_eq!(
        headers["Content-Range"],
        format!("bytes 100-199/{}", film.len())
    );
    assert_eq!(bytes, film[100..200]);
}

#[test]
fn a_page_or_request_it_no_longer_runs_is_answered_as_gone() {
    let mut drive = drive();
    let live = drive.live.clone();
    let (status, _, _, _, _) = said(next_piece(&drive.pages, &live, 99, 0));
    assert_eq!(status, Some(GONE));
    let (status, _, _, _, _) = said(fetched(&drive.pages, "l9", 1, "nr://files/Apps.html", None));
    assert_eq!(status, Some(GONE));
    drive.pages.close(&live);
    let (status, _, _, _, _) = said(fetched(
        &drive.pages,
        &live,
        1,
        "nr://files/Apps.html",
        None,
    ));
    assert_eq!(status, Some(GONE));
}

/// A device keys a page's web view by its name, and closes the page it ran before when the same
/// file comes back after the link did: a name used again would close the new page with the old
/// and leave its view answered by nothing.
#[test]
fn a_page_run_anew_on_a_new_link_is_never_named_as_one_before() {
    let mut drive = drive();
    let before = drive.live.clone();
    let page = drive.top.join("Apps.html");
    let mut next_link = Live::default();
    let Tell::Live { live: anew, .. } = next_link.open("apps".to_owned(), &page) else {
        panic!("not a live page");
    };
    assert_ne!(anew, before);
    let (status, _, _, _, _) = said(fetched(
        &next_link,
        &before,
        1,
        "nr://files/Apps.html",
        None,
    ));
    assert_eq!(
        status,
        Some(GONE),
        "the page of the link before is gone on this one"
    );
    let Tell::Live { live: again, .. } = drive.pages.open("apps".to_owned(), &page) else {
        panic!("not a live page");
    };
    assert!(again != before && again != anew);
}

/// WebKit asks for a page's files all at once, so a page with many long ones has each first
/// piece answered before it asks for any second.
#[test]
fn a_page_asking_for_many_long_bodies_at_once_gets_the_rest_of_each() {
    let drive = drive();
    let live = drive.live.clone();
    let film = std::fs::read(drive.top.join("film.mp4")).unwrap();
    for request in 1..=40 {
        let (status, _, _, _, _) = said(fetched(
            &drive.pages,
            &live,
            request,
            "nr://files/film.mp4",
            None,
        ));
        assert_eq!(status, Some(200));
    }
    let (status, _, from, _, more) = said(next_piece(&drive.pages, &live, 1, PIECE_BYTES));
    assert_eq!(
        (status, from),
        (None, PIECE_BYTES),
        "the first is still held"
    );
    assert_eq!(more, film[PIECE_BYTES as usize..(PIECE_BYTES * 2) as usize]);
}

#[test]
fn a_device_runs_so_many_pages_and_the_oldest_closes_for_one_more() {
    let mut drive = drive();
    let first = drive.live.clone();
    let page = drive.top.join("Apps.html");
    for _ in 1..PAGES_MOST {
        drive.pages.open("apps".to_owned(), &page);
    }
    let (status, _, _, _, _) = said(fetched(
        &drive.pages,
        &first,
        1,
        "nr://files/Apps.html",
        None,
    ));
    assert_eq!(status, Some(200), "still within the most");
    drive.pages.open("apps".to_owned(), &page);
    let (status, _, _, _, _) = said(fetched(
        &drive.pages,
        &first,
        1,
        "nr://files/Apps.html",
        None,
    ));
    assert_eq!(status, Some(GONE));
}

#[test]
fn the_oldest_held_bodies_go_past_so_many_or_so_much_and_the_newest_stays() {
    let bytes = |count: usize| Arc::new(Body::Bytes(vec![0; count]));
    let mut held: VecDeque<(u64, Arc<Body>)> =
        (1..=4).map(|request| (request, bytes(10))).collect();
    keep_within(&mut held, 3, 1_000);
    assert_eq!(
        held.iter().map(|(request, _)| *request).collect::<Vec<_>>(),
        [2, 3, 4]
    );
    held.push_back((5, bytes(25)));
    keep_within(&mut held, 8, 40);
    assert_eq!(
        held.iter().map(|(request, _)| *request).collect::<Vec<_>>(),
        [4, 5]
    );
    held.push_back((6, bytes(100)));
    keep_within(&mut held, 8, 40);
    assert_eq!(
        held.iter().map(|(request, _)| *request).collect::<Vec<_>>(),
        [6]
    );
    // A file's body is read when sent, and holds nothing in memory.
    let file = Arc::new(Body::File {
        path: PathBuf::from("film.mp4"),
        offset: 0,
        length: 1 << 40,
    });
    held.push_front((0, file));
    keep_within(&mut held, 8, 200);
    assert_eq!(held.len(), 2);
}

#[test]
fn a_device_asking_past_the_end_of_a_part_it_was_answered_is_told_it_is_gone() {
    let drive = drive();
    let live = drive.live.clone();
    let (status, _, _, _, _) = said(fetched(
        &drive.pages,
        &live,
        1,
        "nr://files/film.mp4",
        Some("bytes=100-"),
    ));
    assert_eq!(status, Some(206));
    let (status, _, _, _, _) = said(next_piece(&drive.pages, &live, 1, u64::MAX));
    assert_eq!(status, Some(GONE));
}

#[test]
fn a_page_s_log_is_let_go_past_so_many_lines() {
    let mut drive = drive();
    let live = drive.live.clone();
    for missing in 0..LOG_KEPT + 1 {
        let url = format!("nr://files/missing-{missing}.json");
        fetched(&drive.pages, &live, 1, &url, None);
    }
    drive.pages.changes();
    let host = &drive.pages.page(&live).unwrap().answering.host;
    assert!(host.lines(Line::Missing).is_empty());
    assert!(host.take_line().is_none());
}
