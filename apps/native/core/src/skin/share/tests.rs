use super::*;
use crate::skin::{read, shipped, FOLDER};

/// Someone's skins folder, with what they hand out beside it.
struct Person {
    home: tempfile::TempDir,
}

impl Person {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().expect("folder"),
        }
    }

    fn skins(&self) -> PathBuf {
        self.home.path().join(FOLDER)
    }

    fn outbox(&self) -> PathBuf {
        self.home.path().join("outbox")
    }

    /// Writes the skin `name` in their folder.
    fn made(&self, name: &str, described: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = self.skins().join(name);
        std::fs::create_dir_all(&folder).expect("skin");
        std::fs::write(folder.join(FILE), described).expect("skin.json");
        for (inner, holds) in files {
            let at = folder.join(inner);
            std::fs::create_dir_all(at.parent().expect("a folder")).expect("folder");
            std::fs::write(at, holds).expect("file");
        }
        folder
    }

    /// The file of their skin `name`, sent `changed` or as it is.
    fn sends(&self, name: &str, changed: Option<&str>) -> PathBuf {
        let folder = self.skins().join(name);
        let key = read(&folder).expect("a skin").key().to_owned();
        let skins = self.skins();
        let sending = Sending {
            skins: &skins,
            key: &key,
            renamed: &|name| format!("{name} Remix"),
        };
        let filled = |parcel: &mut Parcel| {
            parcel.take_folder(&folder)?;
            if let Some(accent) = changed {
                let dark = serde_json::json!({ "accent": accent });
                parcel.described.insert("dark".to_owned(), dark);
            }
            Ok(changed.is_some())
        };
        sending.file(&self.outbox(), filled).expect("sent")
    }

    fn opens(&self, file: &Path) -> Skin {
        let id = receive(&self.skins(), file, the_app_s).expect("received");
        read(&self.skins().join(id)).expect("a skin")
    }

    /// The folders of the skins they have.
    fn has(&self) -> Vec<String> {
        crate::skin::own(&self.skins())
            .into_iter()
            .map(|skin| skin.id)
            .collect()
    }
}

/// Kingdom as the app ships it, in a folder of the test's.
fn the_app_s(id: &str, parcel: &mut Parcel) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let skin = shipped::skin(folder.path(), id).ok_or_else(|| Error::other("no such theme"))?;
    parcel.take_folder(&skin.folder.expect("its folder"))
}

#[test]
fn a_theme_made_here_travels_whole_as_one_file() {
    let (maker, friend) = (Person::new(), Person::new());
    maker.made(
        "Work.nrskin",
        r##"{ "name": "Our Work", "picture": "p.webp", "dark": { "accent": "#FF8800" }, "new": 1 }"##,
        &[
            ("p.webp", "the picture"),
            ("marks/idle.svg", "<svg/>"),
            (".DS_Store", "the system's"),
            ("notes/.secret", "hidden"),
        ],
    );
    let file = maker.sends("Work.nrskin", None);
    assert_eq!(file.file_name().expect("name"), "Our Work.nrtheme");
    assert!(file.is_file());
    let theirs = friend.opens(&file);
    assert_eq!(
        (theirs.id.as_str(), theirs.name.as_str()),
        ("Our Work.nrskin", "Our Work")
    );
    assert_eq!(theirs.described.dark.accent, "#FF8800");
    assert_eq!(theirs.version(), 1);
    let folder = theirs.folder.expect("its folder");
    let holds = |inner: &str| std::fs::read_to_string(folder.join(inner)).ok();
    assert_eq!(holds("p.webp").as_deref(), Some("the picture"));
    assert_eq!(holds("marks/idle.svg").as_deref(), Some("<svg/>"));
    assert!(holds(".DS_Store").is_none() && holds("notes/.secret").is_none());
    assert!(
        holds(FILE).expect("skin.json").contains("\"new\": 1"),
        "a key not known yet"
    );
    // The maker's own is as it was, and nothing is left half made.
    let own = maker.skins().join("Work.nrskin").join(FILE);
    assert!(!std::fs::read_to_string(own)
        .expect("read")
        .contains("version"));
    for person in [&maker, &friend] {
        let left = std::fs::read_dir(person.skins()).expect("skins").flatten();
        let left: Vec<_> = left
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("installing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
}

#[test]
fn a_file_opened_again_is_the_same_theme_and_a_newer_one_takes_its_place() {
    let (maker, friend) = (Person::new(), Person::new());
    maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[("a.svg", "one")]);
    let first = maker.sends("Work.nrskin", None);
    let had = friend.opens(&first);
    assert_eq!(friend.opens(&first).id, had.id);
    assert_eq!(friend.has(), ["Work.nrskin"], "opened twice, here once");
    // Sent again unchanged, it is the same version.
    assert_eq!(friend.opens(&maker.sends("Work.nrskin", None)).version(), 1);

    maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[("a.svg", "two")]);
    let second = maker.sends("Work.nrskin", None);
    let now = friend.opens(&second);
    assert_eq!(
        (now.version(), now.key()),
        (2, had.key()),
        "known by its id"
    );
    assert_eq!(
        friend.has(),
        ["Work v2.nrskin"],
        "in place of the one before"
    );
    assert_ne!(
        now.folder, had.folder,
        "so nothing read of the old is taken for the new"
    );
    let art = |skin: &Skin| {
        std::fs::read_to_string(skin.inside("a.svg").expect("inside")).expect("the art")
    };
    assert_eq!(art(&now), "two");
    // An older file does not undo a newer one.
    assert_eq!(friend.opens(&first).version(), 2);

    // The one before is kept, and gone back to and forward again.
    let skins = friend.skins();
    assert_eq!(previous(&skins, &now), Some(1));
    let back = read(&skins.join(swap(&skins, &now).expect("back"))).expect("a skin");
    assert_eq!((back.version(), art(&back).as_str()), (1, "one"));
    assert_eq!(previous(&skins, &back), Some(2));
    let forward = read(&skins.join(swap(&skins, &back).expect("forward"))).expect("a skin");
    assert_eq!((forward.version(), art(&forward).as_str()), (2, "two"));
    assert_eq!(friend.has(), ["Work v2.nrskin"]);

    // Only the last one before is kept.
    maker.made(
        "Work.nrskin",
        r#"{ "name": "Work" }"#,
        &[("a.svg", "three")],
    );
    let third = friend.opens(&maker.sends("Work.nrskin", None));
    assert_eq!((third.version(), previous(&skins, &third)), (3, Some(2)));
    let kept = std::fs::read_dir(skins.join(PREVIOUS))
        .expect("kept")
        .count();
    assert_eq!(kept, 1);
}

#[test]
fn someone_else_s_theme_sent_on_is_itself_until_it_is_changed() {
    let (maker, friend, third) = (Person::new(), Person::new(), Person::new());
    maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[]);
    let had = friend.opens(&maker.sends("Work.nrskin", None));
    let passed_on = third.opens(&friend.sends(&had.id, None));
    assert_eq!((passed_on.key(), passed_on.version()), (had.key(), 1));

    let changed = third.opens(&friend.sends(&had.id, Some("#112233")));
    assert_eq!(changed.name, "Work Remix");
    assert_ne!(changed.key(), had.key(), "a theme of its own");
    assert_eq!(third.has(), ["Work.nrskin", "Work Remix.nrskin"]);
    // Changed once more, it is the next version of that one, and the maker's stays apart.
    let again = third.opens(&friend.sends(&had.id, Some("#445566")));
    assert_eq!((again.key(), again.version()), (changed.key(), 2));
    let same = third.opens(&friend.sends(&had.id, Some("#445566")));
    assert_eq!(same.version(), 2, "sent again as it was");
}

#[test]
fn a_theme_of_the_app_s_is_never_replaced_by_a_file() {
    let (sender, friend) = (Person::new(), Person::new());
    let kingdom = shipped::skin(&sender.skins(), "kingdom").expect("Kingdom");
    let whole = kingdom.folder.expect("its folder");
    let sent = receive(&friend.skins(), &whole, the_app_s).expect("the app's own");
    assert_eq!(sent, "kingdom", "the one already there");
    assert!(friend.has().is_empty());
    // A copy someone changed by hand and left the id in is a theme of theirs.
    let copy = sender.made("Mine.nrskin", r#"{ "id": "kingdom", "name": "Mine" }"#, &[]);
    let mine = friend.opens(&copy);
    assert_eq!(mine.id, "Mine.nrskin");
    assert_ne!(mine.key(), "kingdom");
    assert_eq!(
        friend.opens(&copy).id,
        mine.id,
        "and the same one each time"
    );
}

#[test]
fn a_maker_s_own_theme_is_not_overwritten_by_a_file_of_it() {
    let (maker, other) = (Person::new(), Person::new());
    let described = r#"{ "id": "aaaa", "version": 1, "name": "Work" }"#;
    maker.made("Work.nrskin", described, &[("a.svg", "still being drawn")]);
    let old = other.made("Work.nrskin", described, &[("a.svg", "sent last week")]);
    assert_eq!(maker.opens(&old).id, "Work.nrskin");
    let theirs = r#"{ "id": "aaaa", "version": 9, "name": "Work" }"#;
    let raised = other.made("Theirs.nrskin", theirs, &[("a.svg", "someone else's")]);
    let beside = maker.opens(&raised);
    assert_eq!(beside.id, "Work 2.nrskin");
    let mine = maker.skins().join("Work.nrskin/a.svg");
    assert_eq!(
        std::fs::read_to_string(mine).expect("mine"),
        "still being drawn"
    );
}

/// A zip of `entries`, as anyone's program may write one.
fn zip(at: &Path, entries: &[(&str, &[u8])]) {
    use std::io::Write as _;
    let mut whole = Vec::new();
    let mut index = Vec::new();
    for (name, bytes) in entries {
        let offset = whole.len() as u32;
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        let fields = |out: &mut Vec<u8>| {
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(crc.sum().to_le_bytes());
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
        };
        whole.extend(b"PK\x03\x04");
        fields(&mut whole);
        whole.extend(name.as_bytes());
        whole.extend(*bytes);
        index.extend(b"PK\x01\x02\x14\0");
        fields(&mut index);
        index.extend([0; 10]);
        index.extend(offset.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let start = whole.len() as u32;
    let count = (entries.len() as u16).to_le_bytes();
    whole.extend(&index);
    whole.extend(b"PK\x05\x06\0\0\0\0");
    whole.extend(count);
    whole.extend(count);
    whole.extend((index.len() as u32).to_le_bytes());
    whole.extend(start.to_le_bytes());
    whole.extend([0, 0]);
    std::fs::File::create(at)
        .and_then(|mut file| file.write_all(&whole))
        .expect("written");
}

#[test]
fn a_file_that_is_no_theme_or_reaches_outside_itself_leaves_nothing() {
    let friend = Person::new();
    let file = friend.home.path().join("x.nrtheme");
    let json: &[u8] = br#"{ "name": "X" }"#;
    let refuses = |what: &str| {
        assert!(
            receive(&friend.skins(), &file, the_app_s).is_err(),
            "{what}"
        );
        assert!(friend.has().is_empty(), "{what}");
        let left = std::fs::read_dir(friend.skins()).expect("skins").count();
        assert_eq!(left, 0, "{what} left something");
        assert!(!friend.home.path().join("out.txt").exists(), "{what}");
    };
    std::fs::write(&file, "not a zip").expect("written");
    refuses("no zip");
    zip(&file, &[("readme.txt", b"hello")]);
    refuses("a zip of something else");
    zip(&file, &[(FILE, b"{ broken")]);
    refuses("a description that cannot be read");
    for out in [
        "../out.txt",
        "/out.txt",
        "a/../../out.txt",
        "a\\..\\out.txt",
    ] {
        zip(&file, &[(FILE, json), (out, b"x")]);
        refuses(out);
    }
    zip(&file, &[(FILE, json), ("a/b/c/d/e/f/g/h.svg", b"x")]);
    refuses("too deep");
    zip(
        &file,
        &[
            (FILE, json),
            ("a.svg", b"x"),
            ("A.svg/b", b"x"),
            ("a.svg/b", b"x"),
        ],
    );
    refuses("a file where a folder goes");
    let many: Vec<String> = (0..=INSTALL_MOST_FILES)
        .map(|n| format!("{n}.svg"))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = many.iter().map(|n| (n.as_str(), &b""[..])).collect();
    entries.push((FILE, json));
    zip(&file, &entries);
    refuses("too many files");
}

#[test]
fn a_folder_zipped_by_hand_is_read_from_one_folder_down() {
    let friend = Person::new();
    let file = friend.home.path().join("Castle.nrtheme");
    zip(
        &file,
        &[
            ("Castle.nrskin/skin.json", br#"{ "name": "Castle" }"#),
            ("Castle.nrskin/a.svg", b"<svg/>"),
            ("__MACOSX/Castle.nrskin/._a.svg", b"the system's"),
        ],
    );
    let castle = friend.opens(&file);
    assert_eq!(castle.name, "Castle");
    let mut files = Vec::new();
    gather(
        &castle.folder.expect("folder"),
        Path::new(""),
        0,
        &mut files,
    )
    .expect("files");
    let mut names: Vec<_> = files.into_iter().map(|(inner, _)| inner).collect();
    names.sort();
    assert_eq!(names, [Path::new("a.svg"), Path::new(FILE)]);
}

#[test]
fn a_skin_s_folder_sent_as_before_is_taken_in_without_its_links() {
    let friend = Person::new();
    let sent = friend.home.path().join("Castle.nrskin");
    std::fs::create_dir_all(sent.join("marks")).expect("marks");
    std::fs::write(sent.join("marks/idle.svg"), "<svg/>").expect("mark");
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", sent.join("hosts.svg")).expect("link");
    let castle = friend.opens(&sent);
    assert_eq!(
        (castle.id.as_str(), castle.name.as_str()),
        ("Castle.nrskin", "Castle")
    );
    assert!(castle.inside("marks/idle.svg").expect("inside").exists());
    assert!(
        !castle.inside("hosts.svg").expect("inside").exists(),
        "a link is left behind"
    );
    assert_eq!(
        friend.opens(&sent).id,
        "Castle.nrskin",
        "the same one again"
    );
    let not_a_skin = friend.home.path().join("Castle");
    std::fs::create_dir_all(&not_a_skin).expect("folder");
    assert!(!is_theme(&not_a_skin));
    assert!(receive(&friend.skins(), &not_a_skin, the_app_s).is_err());
}

#[test]
fn another_writer_s_files_beside_the_themes_are_left_alone() {
    let friend = Person::new();
    let theirs = friend.skins().join(".Castle.installing");
    std::fs::create_dir_all(&theirs).expect("folder");
    std::fs::write(theirs.join("mine"), "mine").expect("written");
    let path = friend.made("Castle.nrskin", "{}", &[(".skin.json.new", "mine")]);
    let other = Person::new();
    let sent = other.made("Moat.nrskin", "{}", &[]);
    friend.opens(&sent);
    assert!(theirs.join("mine").exists());
    crate::skin::set_style(&path, Some("kingdom")).expect("styled");
    let other = std::fs::read_to_string(path.join(".skin.json.new")).expect("still there");
    assert_eq!(other, "mine");
}

#[test]
fn a_name_is_one_any_system_can_hold() {
    assert_eq!(file_name("Night: a/b?"), "Night- a-b-");
    assert_eq!(file_name("  ..  "), "Theme");
    assert_eq!(file_name("…"), "…");
    assert_eq!(file_name(&"x".repeat(300)).len(), MOST_NAME);
}

#[test]
fn a_theme_sent_does_not_say_where_its_photograph_was_taken() {
    let (maker, friend) = (Person::new(), Person::new());
    let words = r#"<x exif:GPSLatitude="41,52.68N"/>"#;
    maker.made(
        "Beach.nrskin",
        r#"{ "picture": "p.jpg" }"#,
        &[("p.jpg", words)],
    );
    let beach = friend.opens(&maker.sends("Beach.nrskin", None));
    let sent = std::fs::read_to_string(beach.inside("p.jpg").expect("inside")).expect("picture");
    assert!(!sent.contains("41,52"), "{sent}");
    let own = maker.skins().join("Beach.nrskin/p.jpg");
    assert_eq!(std::fs::read_to_string(own).expect("the maker's"), words);
}
