use super::*;

/// The key of these tests and a list signed with it, in minisign's format, made with OpenSSL's
/// Ed25519. The secret key was discarded.
const TEST_KEY: &str = "RWRig3ArxZaPAW0GCS7u/ZX4auBJtLfzZTKJP7vqQpU7jvsf5szZTxNk";
const SIGNED: &str = include_str!("signed-list");

/// Gives this test's library `themes`, as if its list had come.
pub(crate) fn serve(kept: &Path, themes: Vec<Entry>) {
    with(|library| {
        *library = Library::open(home(kept));
        library.list = Arc::new(List { serial: 1, themes });
    });
}

/// The ids of the themes this test's library was asked for since the last time.
pub(crate) fn asked_for() -> Vec<String> {
    with(|library| {
        std::iter::from_fn(|| library.next_request())
            .filter_map(|(step, _)| match step {
                Step::Theme { id, .. } => Some(id),
                _ => None,
            })
            .collect()
    })
}

fn home(kept: &Path) -> Home {
    Home {
        address: "http://localhost:1".to_owned(),
        key: TEST_KEY.to_owned(),
        kept: kept.to_owned(),
    }
}

fn said(body: &str) -> Reply {
    Reply {
        status: 200,
        body: body.to_owned(),
        failure: String::new(),
    }
}

fn digest_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn a_list_is_taken_only_as_its_maker_signed_it() {
    let list = read(SIGNED, TEST_KEY).expect("signed");
    let ids: Vec<&str> = list.themes.iter().map(|entry| entry.id.as_str()).collect();
    // Not one that needs a later version, takes the name of one of the app's, or names a file
    // that is none.
    assert_eq!((list.serial, ids), (7, vec!["tidal-wave"]));
    assert!(read(&SIGNED.replace("Tidal", "Total"), TEST_KEY).is_err());
    assert!(read(SIGNED, "").is_err());
    assert!(read(SIGNED.split_once('\n').expect("two parts").1, TEST_KEY).is_err());
    assert!(read("", TEST_KEY).is_err());
}

#[test]
fn the_list_is_asked_for_once_a_day_and_sooner_after_a_failure() {
    let folder = tempfile::tempdir().expect("folder");
    let mut library = Library::open(home(folder.path()));
    let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let after = |seconds| start + Duration::from_secs(seconds);
    assert!(library.look(start) && !library.look(after(60)));
    let (step, request) = library.next_request().expect("a request");
    assert_eq!(request.url, "http://localhost:1/list");
    assert!(request.headers.is_empty(), "it says nothing of who asks");
    assert!(library.next_request().is_none());
    let nobody = Reply {
        failure: "offline".to_owned(),
        ..Reply::default()
    };
    assert_eq!(library.answered(step, &nobody), News::Nothing);
    assert!(!library.look(after(200)) && library.look(after(400)));
    let (step, _) = library.next_request().expect("a request");
    assert_eq!(library.answered(step, &said(SIGNED)), News::Listed);
    assert!(!library.look(after(80_000)) && library.look(after(87_000)));

    // It is there at the next start, which asks no sooner, and an older one never takes its place.
    let mut again = Library::open(home(folder.path()));
    assert_eq!(again.list.serial, 7);
    assert!(!again.look(after(80_000)) && again.look(after(87_000)));
    let mut clock_set_back = Library::open(home(folder.path()));
    assert!(clock_set_back.look(start - Duration::from_secs(999_999)));
    again.list = Arc::new(List {
        serial: 8,
        themes: Vec::new(),
    });
    assert_eq!(again.answered(Step::List, &said(SIGNED)), News::Nothing);
    assert_eq!(again.list.serial, 8);
    // Without a key there is no library.
    assert!(!Library::default().look(start));
}

#[test]
fn a_list_that_is_not_here_is_asked_for_whatever_was_kept_of_when_it_came() {
    let folder = tempfile::tempdir().expect("folder");
    let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let mut library = Library::open(home(folder.path()));
    assert!(library.look(start));
    let (step, _) = library.next_request().expect("a request");
    assert_eq!(library.answered(step, &said(SIGNED)), News::Listed);
    std::fs::remove_file(folder.path().join(LIST)).expect("lost");
    assert!(Library::open(home(folder.path())).look(start));

    std::fs::write(folder.path().join(LIST), SIGNED).expect("written");
    for no_time in [&u64::MAX.to_string(), "soon", ""] {
        std::fs::write(folder.path().join(CAME), no_time).expect("written");
        let mut library = Library::open(home(folder.path()));
        assert_eq!(library.list.serial, 7);
        assert!(library.look(start), "{no_time}");
    }
}

#[test]
fn a_list_that_could_not_be_kept_is_asked_for_again_at_the_next_start() {
    let folder = tempfile::tempdir().expect("folder");
    let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let mut library = Library::open(home(folder.path()));
    // A folder with something in it, which no file can be moved over.
    std::fs::create_dir_all(folder.path().join(LIST).join("x")).expect("in the way");
    assert!(library.look(start));
    let (step, _) = library.next_request().expect("a request");
    assert_eq!(library.answered(step, &said(SIGNED)), News::Listed);
    assert!(!folder.path().join(CAME).exists());
}

#[test]
fn a_theme_is_taken_only_as_the_list_has_it() {
    let folder = tempfile::tempdir().expect("folder");
    let mut library = Library::open(home(folder.path()));
    let entry = Entry {
        id: "tidal-wave".to_owned(),
        version: 3,
        file: digest_of(b"the theme"),
        bytes: 9,
        ..Entry::default()
    };
    library.list = Arc::new(List {
        serial: 1,
        themes: vec![entry.clone()],
    });
    assert!(!library.get("nobody-s"));
    let mut fetched = |holds: &[u8]| {
        assert!(library.get("tidal-wave") && library.get("tidal-wave"));
        let (step, request) = library.next_request().expect("a request");
        assert_eq!(
            request.url,
            format!("http://localhost:1/files/{}", entry.file)
        );
        assert!(library.next_request().is_none(), "asked for once");
        assert_eq!(request.most, entry.bytes, "and no more of it is taken");
        let partial = request.into.expect("a file");
        std::fs::write(&partial, holds).expect("written");
        (library.answered(step, &said("")), partial)
    };
    let (news, partial) = fetched(b"the theme");
    assert_eq!(news, News::Theme("tidal-wave".to_owned(), 3, partial));
    for wrong in [b"the thing".as_slice(), b"the theme and more"] {
        let (news, partial) = fetched(wrong);
        assert!(matches!(news, News::Failed(id, _) if id == "tidal-wave"));
        assert!(!partial.exists(), "nothing of it stays");
    }
}

#[test]
fn previews_come_a_few_at_a_time_the_last_scrolled_to_first() {
    let folder = tempfile::tempdir().expect("folder");
    let mut library = Library::open(home(folder.path()));
    let pictures: Vec<Vec<u8>> = (0..80u8).map(|at| vec![at; 4]).collect();
    for picture in &pictures {
        assert_eq!(library.preview(&digest_of(picture)), (None, true));
        assert_eq!(library.preview(&digest_of(picture)), (None, false));
    }
    assert_eq!(library.preview("../../secret"), (None, false));
    let sent: Vec<(Step, Request)> = std::iter::from_fn(|| library.next_request()).collect();
    assert_eq!(sent.len(), PREVIEWS_AT_ONCE);
    let (step, request) = sent.into_iter().next().expect("one");
    let last = digest_of(&pictures[79]);
    assert!(request.url.ends_with(&last));
    assert_eq!(request.most, MOST_PREVIEW);
    std::fs::write(request.into.expect("a file"), &pictures[79]).expect("written");
    assert_eq!(library.answered(step, &said("")), News::Shown);
    assert_eq!(
        library.preview(&last),
        (Some(folder.path().join(&last)), false)
    );
    // The first asked for were scrolled past, and are asked for again when they come back.
    assert_eq!(library.preview(&digest_of(&pictures[0])), (None, true));

    // Kept for the next start, until the list no longer names it.
    let mut again = Library::open(home(folder.path()));
    assert!(again.here.contains(&last));
    again.forget_previews();
    assert!(!folder.path().join(&last).exists());
}
