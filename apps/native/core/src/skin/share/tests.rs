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

    fn receives(&self, file: &Path) -> Result<String> {
        unpack(&self.skins(), file, the_app_s)?.install()
    }

    /// The theme `made`, brought here from another of the person's computers.
    #[cfg(unix)]
    fn carries(&self, from: &Self, made: carried::Made) -> Skin {
        let key = made.key.clone();
        let mut coming = carried::Coming::begin(&self.skins(), made).expect("begun");
        loop {
            let (_, at) = coming.wants();
            let part = carried::part(&from.skins(), &key, at).expect("a part");
            if let Some(id) = coming.take(&part).expect("taken") {
                return read(&self.skins().join(id)).expect("a skin");
            }
        }
    }

    fn opens(&self, file: &Path) -> Skin {
        let id = self.receives(file).expect("received");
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
            ("desktop.ini", "IconResource=C:\\Users\\Ada\\castle.ico"),
            ("marks/thumbs.db", "Windows' small pictures"),
            // Windows takes no such name.
            #[cfg(unix)]
            ("Icon\r", "a Mac's"),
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
    for own in ["desktop.ini", "marks/thumbs.db", "Icon\r"] {
        assert!(holds(own).is_none(), "{own} is the system's own");
    }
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
    let sent = friend.receives(&whole).expect("the app's own");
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
        assert!(friend.receives(&file).is_err(), "{what}");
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
    assert!(friend.receives(&not_a_skin).is_err());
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
    Parcel::of(&read(&path).expect("a skin"))
        .and_then(|castle| castle.write_described())
        .expect("written");
    let other = std::fs::read_to_string(path.join(".skin.json.new")).expect("still there");
    assert_eq!(other, "mine");
}

#[test]
fn a_name_is_one_any_system_can_hold() {
    assert_eq!(file_name("Night: a/b?"), "Night- a-b-");
    assert_eq!(file_name("  ..  "), "Theme");
    assert_eq!(file_name("…"), "…");
    assert_eq!(file_name(&"x".repeat(300)).len(), MOST_NAME);
    // Its ending, its version and a number are added to it.
    for letter in ["🌙", "語", "é"] {
        let long = file_name(&letter.repeat(300));
        assert!(long.len() <= MOST_NAME_BYTES, "{long}");
        let folder = format!("{long} v{} 10000.{EXTENSION}", u64::MAX);
        assert!(folder.len() <= 255, "{}", folder.len());
    }
    // Windows has devices of these names, whatever ending follows.
    for (name, held) in [
        ("Aux", "Aux-"),
        ("con", "con-"),
        ("NUL.2", "NUL-.2"),
        ("COM1", "COM1-"),
        ("LPT³", "LPT³-"),
        ("Aux in", "Aux in"),
        ("COM0", "COM0"),
        ("COM10", "COM10"),
        ("Console", "Console"),
    ] {
        assert_eq!(file_name(name), held);
    }
}

#[test]
fn a_file_no_other_system_can_name_goes_under_a_name_it_can() {
    use crate::theme::Mode;
    let described = r#"{ "name": "What now?.jpg", "picture": "What now?.jpg",
         "dark": { "picture": "aux/a:b.png" }, "fonts": { "code": "What now-.jpg" } }"#;
    let files = [
        ("What now?.jpg", "day"),
        ("What now-.jpg", "code"),
        ("aux/a:b.png", "night"),
        ("marks/idle.svg", "<svg/>"),
    ];
    let is_named_for_any = |night: &Skin| {
        assert_eq!(night.name, "What now?.jpg", "a name is not a file's");
        let holds = |path: Option<PathBuf>| {
            std::fs::read_to_string(path.expect("inside")).expect("the file it names")
        };
        assert_eq!(holds(night.picture(Mode::Light)), "day");
        assert_eq!(holds(night.picture(Mode::Dark)), "night");
        assert_eq!(holds(night.face(crate::skin::FaceRole::Code)), "code");
        assert_eq!(holds(night.inside("marks/idle.svg")), "<svg/>");
        let mut files = Vec::new();
        let folder = night.folder.as_ref().expect("folder");
        gather(folder, Path::new(""), 0, &mut files).expect("files");
        let mut names: Vec<_> = files
            .iter()
            .map(|(inner, _)| inner.to_string_lossy().replace('\\', "/"))
            .collect();
        names.sort();
        let expected = [
            "What now- 2.jpg",
            "What now-.jpg",
            "aux-/a-b.png",
            "marks/idle.svg",
            FILE,
        ];
        assert_eq!(names, expected);
    };
    // Zipped by hand on a system that takes such names.
    let friend = Person::new();
    let file = friend.home.path().join("Night.nrtheme");
    let mut entries = vec![(FILE, described.as_bytes())];
    entries.extend(files.map(|(name, holds)| (name, holds.as_bytes())));
    zip(&file, &entries);
    is_named_for_any(&friend.opens(&file));
    // And sent from one.
    #[cfg(unix)]
    {
        let maker = Person::new();
        maker.made("Night.nrskin", described, &files);
        let friend = Person::new();
        let night = friend.opens(&maker.sends("Night.nrskin", None));
        is_named_for_any(&night);
        // Sent again as it is, it is the same version still.
        let again = friend.opens(&maker.sends("Night.nrskin", None));
        assert_eq!((again.id, again.described.version), (night.id, Some(1)));
        // And on its way to another of the maker's computers, where it is the same theme.
        let own = read(&maker.skins().join("Night.nrskin")).expect("a skin");
        let made = carried::made(&maker.skins(), &own).expect("what it is");
        let other = Person::new();
        let night = other.carries(&maker, made.clone());
        is_named_for_any(&night);
        let same = carried::same(&other.skins(), &made).expect("the same theme");
        assert_eq!(same.id, night.id);
    }
}

#[test]
fn a_file_s_name_is_no_longer_than_any_system_holds() {
    let long = "a".repeat(250);
    let files = [
        format!("{long}?.png"),
        format!("{long}-.png"),
        format!("{}.png", "語".repeat(200)),
        format!("{}/idle.svg", "é".repeat(200)),
        format!("aux.{long}"),
        "b".repeat(300),
        format!("{}.{}", "c".repeat(100), "d".repeat(200)),
    ];
    let held = held_as(&files.map(PathBuf::from));
    let mut names = BTreeSet::new();
    for held in &held {
        for part in held.components() {
            let name = part.as_os_str().to_str().expect("UTF-8");
            assert!(name.len() <= 255, "{} bytes: {name}", name.len());
        }
        assert!(names.insert(held.clone()), "{} twice", held.display());
    }
    let ends = |at: usize, ending: &str| slashed(&held[at]).ends_with(ending);
    assert!(ends(0, " 2.png") && ends(1, "-.png") && ends(2, "語.png"));
    assert!(ends(3, "é/idle.svg"));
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

/// A theme's file with `named` entries that all are the one deflate stream `stream`.
fn one_stream_named(at: &Path, stream: &[u8], named: usize) {
    let mut whole = Vec::new();
    let header = |out: &mut Vec<u8>, name: &str| {
        out.extend([20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend((stream.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
    };
    whole.extend(b"PK\x03\x04");
    header(&mut whole, "f");
    whole.extend(b"f");
    whole.extend(stream);
    let start = whole.len() as u32;
    for at in 0..named {
        let name = format!("f{at:05}");
        whole.extend(b"PK\x01\x02\x14\0");
        header(&mut whole, &name);
        whole.extend([0; 14]);
        whole.extend(name.as_bytes());
    }
    let length = whole.len() as u32 - start;
    whole.extend(b"PK\x05\x06\0\0\0\0");
    whole.extend((named as u16).to_le_bytes());
    whole.extend((named as u16).to_le_bytes());
    whole.extend(length.to_le_bytes());
    whole.extend(start.to_le_bytes());
    whole.extend([0, 0]);
    std::fs::write(at, whole).expect("written");
}

#[test]
fn a_file_made_to_be_unpacked_for_ever_is_refused_at_once() {
    let friend = Person::new();
    let file = friend.home.path().join("x.nrtheme");
    // Empty blocks, which take work and give nothing: many in one entry, or a few in each of many.
    let empty = |bytes: usize| [[2, 8, 0x20, 0x80, 0].repeat(bytes / 5), vec![3, 0]].concat();
    let start = std::time::Instant::now();
    one_stream_named(&file, &empty(60_000_000), 1);
    assert!(friend.receives(&file).is_err());
    one_stream_named(&file, &empty(60_000), 1_900);
    assert!(friend.receives(&file).is_err());
    // An index as long as one can be.
    one_stream_named(&file, &[3, 0], 65_000);
    assert!(friend.receives(&file).is_err());
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_no_theme() {
    let friend = Person::new();
    let private = friend.home.path().join("private");
    std::fs::create_dir_all(&private).expect("folder");
    std::fs::write(private.join("id_rsa"), "secret").expect("written");
    let link = friend.home.path().join("Cool.nrskin");
    std::os::unix::fs::symlink(&private, &link).expect("link");
    assert!(friend.receives(&link).is_err());
    assert!(friend.has().is_empty());
}

#[test]
fn an_older_file_never_takes_the_place_of_one_that_went_back_to_it() {
    let (maker, friend) = (Person::new(), Person::new());
    let sends = |holds: &str| {
        maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[("a.svg", holds)]);
        maker.sends("Work.nrskin", None)
    };
    let (red, blue, red_again) = (sends("red"), sends("blue"), sends("red"));
    friend.opens(&red);
    assert_eq!(friend.opens(&red_again).version(), 3);
    let now = friend.opens(&blue);
    assert_eq!(now.version(), 3);
    let art = std::fs::read_to_string(now.inside("a.svg").expect("inside")).expect("art");
    assert_eq!(art, "red");
}

/// Makes the ledger of `skins` one that can't be written while `then` runs.
fn with_a_ledger_that_fails(skins: &Path, then: impl FnOnce()) {
    let ledger = skins.join(LEDGER);
    let kept = skins.join("kept");
    let _ = std::fs::rename(&ledger, &kept);
    // A folder with something in it, which no file can be moved over.
    std::fs::create_dir_all(ledger.join("x")).expect("folder");
    then();
    std::fs::remove_dir_all(&ledger).expect("taken away");
    let _ = std::fs::rename(kept, ledger);
}

#[test]
fn an_update_or_a_way_back_that_fails_leaves_the_theme_as_it_was() {
    let (maker, friend) = (Person::new(), Person::new());
    let sends = |holds: &str| {
        maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[("a.svg", holds)]);
        maker.sends("Work.nrskin", None)
    };
    let holds = |skins: &Path| {
        let mut files: Vec<String> = Vec::new();
        for folder in [skins.to_path_buf(), skins.join(PREVIOUS)] {
            let found = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            files.extend(
                found
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ending| ending == EXTENSION))
                    .map(|path| {
                        let inner = path.strip_prefix(skins).expect("inside");
                        inner.to_string_lossy().replace('\\', "/")
                    }),
            );
        }
        files.sort();
        files
    };
    let skins = friend.skins();
    friend.opens(&sends("one"));
    let second = sends("two");
    with_a_ledger_that_fails(&skins, || {
        assert!(friend.receives(&second).is_err());
        assert_eq!(holds(&skins), ["Work.nrskin"], "the one in use is there");
    });
    // It was read and only can't be written again.
    let Ok(Arrived::New(update)) = unpack(&skins, &second, the_app_s) else {
        panic!("a version that is not here");
    };
    let (had, mut ledger) = (here(&skins, update.parcel.id()), Ledger::read(&skins));
    assert!(had.is_some());
    with_a_ledger_that_fails(&skins, || {
        assert!(update.take_place(had, &mut ledger).is_err());
        assert_eq!(holds(&skins), ["Work.nrskin"], "and is back in its place");
    });
    drop((update, ledger));
    let now = friend.opens(&second);
    let both = [".previous/Work.nrskin", "Work v2.nrskin"];
    assert_eq!(holds(&skins), both);
    with_a_ledger_that_fails(&skins, || {
        // The way back is read from the ledger, so it is there and only can't be written.
        let mut ledger = Ledger::default();
        let was = ledger.received.entry(now.key().to_owned()).or_default();
        was.previous = "Work.nrskin".to_owned();
        assert!(swap_in(&skins, &now, ledger).is_err());
        assert_eq!(holds(&skins), both);
    });
    assert_eq!(swap(&skins, &now).expect("back"), "Work.nrskin");

    // Settings that were not kept as an update came go on from where the theme is now.
    assert_eq!(
        super::now(&skins, "Work v2.nrskin").as_deref(),
        Some("Work.nrskin")
    );
    assert_eq!(super::now(&skins, "Gone.nrskin"), None);
    assert_eq!(super::now(&skins, "../Work.nrskin"), None);
}

/// The names in the folder of the versions before.
fn kept_before(skins: &Path) -> Vec<String> {
    let mut kept: Vec<String> = std::fs::read_dir(skins.join(PREVIOUS))
        .expect("kept")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    kept.sort();
    kept
}

#[test]
fn a_version_no_theme_goes_back_to_is_taken_away_the_next_time_if_it_would_not_go() {
    let (maker, friend) = (Person::new(), Person::new());
    maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[]);
    let work = friend.opens(&maker.sends("Work.nrskin", None));
    let previous = friend.skins().join(PREVIOUS);
    for left in ["Left.nrskin", "Kept.nrskin", "Unknown.nrskin", "notes"] {
        std::fs::create_dir_all(previous.join(left)).expect("folder");
    }
    // Two would not go, but a part of the ledger only a later version knows goes back to one.
    let ledger = friend.skins().join(LEDGER);
    let mut kept: Value =
        serde_json::from_slice(&std::fs::read(&ledger).expect("ledger")).expect("ledger");
    kept["received"][work.key()]["leaving"] = serde_json::json!([
        "Left.nrskin",
        "Kept.nrskin",
        "../Work.nrskin",
        "Gone.nrskin"
    ]);
    kept["later"] = serde_json::json!({ "x": { "previous": "Kept.nrskin" } });
    std::fs::write(&ledger, kept.to_string()).expect("written");
    maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[("a.svg", "new")]);
    friend.opens(&maker.sends("Work.nrskin", None));
    assert_eq!(friend.has(), ["Work v2.nrskin"]);
    let left = ["Kept.nrskin", "Unknown.nrskin", "Work.nrskin", "notes"];
    assert_eq!(kept_before(&friend.skins()), left);
}

/// `friend` has the second version of a theme, and the first to go back to; and the file of
/// another theme, which they have not opened.
fn with_a_version_before() -> (Person, PathBuf) {
    let (maker, friend) = (Person::new(), Person::new());
    for art in ["one", "two"] {
        maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[("a.svg", art)]);
        friend.opens(&maker.sends("Work.nrskin", None));
    }
    assert_eq!(kept_before(&friend.skins()), ["Work.nrskin"]);
    maker.made("Moat.nrskin", r#"{ "name": "Moat" }"#, &[]);
    let moat = friend.home.path().join("Moat.nrtheme");
    std::fs::copy(maker.sends("Moat.nrskin", None), &moat).expect("copied");
    (friend, moat)
}

#[test]
fn a_damaged_ledger_costs_no_theme_its_version_before() {
    let (friend, moat) = with_a_version_before();
    let skins = friend.skins();
    std::fs::write(skins.join(LEDGER), "{ cut sh").expect("damaged");
    friend.opens(&moat);
    assert_eq!(kept_before(&skins), ["Work.nrskin"]);
    // What it held is set aside, not written over.
    let aside = std::fs::read_to_string(skins.join(DAMAGED)).expect("set aside");
    assert_eq!(aside, "{ cut sh");
    let again = Ledger::look(&skins);
    assert_eq!(again.received.len(), 1, "it goes on from there");
}

#[cfg(unix)]
#[test]
fn a_ledger_that_can_t_be_read_now_is_not_written_over() {
    use std::os::unix::fs::PermissionsExt as _;
    let (friend, moat) = with_a_version_before();
    let skins = friend.skins();
    let ledger = skins.join(LEDGER);
    let may = |mode| {
        std::fs::set_permissions(&ledger, std::fs::Permissions::from_mode(mode)).expect("set");
    };
    let was = std::fs::read(&ledger).expect("ledger");
    may(0o000);
    if std::fs::read(&ledger).is_ok() {
        return; // This user may read anything.
    }
    assert!(friend.receives(&moat).is_err());
    assert_eq!(friend.has(), ["Work v2.nrskin"]);
    assert_eq!(kept_before(&skins), ["Work.nrskin"]);
    may(0o600);
    assert_eq!(std::fs::read(&ledger).expect("ledger"), was);
    friend.opens(&moat);
    let work = read(&skins.join("Work v2.nrskin")).expect("a skin");
    assert_eq!(previous(&skins, &work), Some(1));
}

#[test]
fn a_ledger_is_read_however_much_it_remembers() {
    let (friend, _) = with_a_version_before();
    let skins = friend.skins();
    let mut ledger = Ledger::read(&skins);
    let long = "x".repeat(2 * 1024 * 1024);
    ledger.other.insert("later".to_owned(), long.into());
    ledger.write(&skins).expect("written");
    drop(ledger);
    assert_eq!(Ledger::look(&skins).received.len(), 1);
}

#[test]
fn a_ledger_of_a_size_none_has_is_neither_read_nor_written_over() {
    let (friend, moat) = with_a_version_before();
    let ledger = friend.skins().join(LEDGER);
    let file = std::fs::File::create(&ledger).expect("a ledger");
    file.set_len(MOST_LEDGER + 1).expect("a large one");
    assert!(friend.receives(&moat).is_err());
    let length = std::fs::metadata(&ledger).expect("still there").len();
    assert_eq!(length, MOST_LEDGER + 1);
}

#[test]
fn themes_sent_at_once_are_all_remembered() {
    let maker = Person::new();
    let names: Vec<String> = (0..8).map(|at| format!("T{at}.nrskin")).collect();
    for name in &names {
        maker.made(name, "{}", &[("a.svg", name)]);
    }
    std::thread::scope(|scope| {
        for name in &names {
            scope.spawn(|| maker.sends(name, None));
        }
    });
    assert_eq!(Ledger::look(&maker.skins()).sent.len(), names.len());
}

#[test]
fn a_received_theme_changed_by_hand_goes_out_as_one_of_its_own() {
    let (maker, friend, third) = (Person::new(), Person::new(), Person::new());
    maker.made("Work.nrskin", r#"{ "name": "Work" }"#, &[]);
    let first = maker.sends("Work.nrskin", None);
    let (had, theirs) = (friend.opens(&first), third.opens(&first));
    let file = had.folder.as_ref().expect("folder").join(FILE);
    let mut described: Value =
        serde_json::from_slice(&std::fs::read(&file).expect("read")).expect("json");
    described["style"] = "kingdom".into();
    std::fs::write(&file, described.to_string()).expect("written");
    let changed = third.opens(&friend.sends(&had.id, None));
    assert_ne!(changed.key(), theirs.key(), "the maker's stays as it was");
    assert_eq!(changed.name, "Work Remix");
    assert_eq!(third.has(), ["Work.nrskin", "Work Remix.nrskin"]);
    // The file it came from, opened again, does not undo what was changed.
    assert_eq!(friend.opens(&first).described.style, "kingdom");
}
