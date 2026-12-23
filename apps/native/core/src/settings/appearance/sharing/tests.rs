use super::*;
use crate::settings::appearance::changes::ByTheme;
use crate::settings::appearance::{well_formed, PICTURE_ACTION};
use crate::skin::{FILE, FOLDER};

/// A person's settings with a folder of their own for themes.
fn person() -> (tempfile::TempDir, Settings) {
    let home = tempfile::tempdir().expect("folder");
    let settings = Settings::open(&home.path().join("settings.json"));
    (home, settings)
}

fn sent(settings: &Settings, home: &tempfile::TempDir, id: &str) -> PathBuf {
    let outbox = home.path().join("outbox");
    settings.send(id, &outbox, "en").expect("sent")
}

fn make(home: &tempfile::TempDir, name: &str, described: &str) {
    let folder = home.path().join(FOLDER).join(name);
    std::fs::create_dir_all(&folder).expect("skin");
    std::fs::write(folder.join(FILE), described).expect("skin.json");
}

/// Both modes' colours, whoever's theme they are of.
fn looks(settings: &Settings) -> [ThemeChoice; 2] {
    MODES.map(|mode| ThemeChoice {
        preset: String::new(),
        ..settings.theme_of(mode).clone()
    })
}

#[test]
fn a_theme_arrives_as_the_sender_sees_it_and_the_sender_s_stays_as_it_was() {
    let ((home, mut mine), (_friend, mut theirs)) = (person(), person());
    assert!(mine.choose_skin("ronin"));
    assert!(mine.act("appearance.dark.background", "#0A0B0C"));
    assert!(mine.act("appearance.light.foreground", "#202020"));
    assert!(mine.act("appearance.light.idle", "#777777"));
    assert!(mine.act("appearance.dark.contrast", "71"));
    assert!(mine.act(PICTURE_ACTION, "30"));
    let before = mine.clone();
    let file = sent(&mine, &home, "");
    assert_eq!(mine, before, "sending changes nothing here");
    assert_eq!(file.file_name().expect("name"), "Ronin Remix.nrtheme");
    assert!(theirs.receive(&file).expect("received"));
    assert_eq!(looks(&theirs), looks(&mine));
    let worn = theirs.folder_skin().expect("it is on");
    assert_eq!((worn.name.as_str(), worn.strength()), ("Ronin Remix", 30.0));
    assert_eq!(theirs.changed(), 0, "none of it is a change of theirs");
    assert!(worn.picture(Mode::Dark).expect("its picture").exists());
}

#[test]
fn the_app_s_own_theme_sent_as_it_is_is_the_one_the_receiver_has() {
    for id in ["ronin", "nord", "northroom", "terminal"] {
        let ((home, mut mine), (_friend, mut theirs)) = (person(), person());
        assert!(mine.choose_skin(id));
        assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
        assert_eq!(theirs.skin, id);
        assert_eq!(looks(&theirs), looks(&mine), "{id}");
    }
}

#[test]
fn a_colour_theme_someone_changed_can_be_sent_too() {
    let ((home, mut mine), (_friend, mut theirs)) = (person(), person());
    // Northroom's terminal is xterm's, which a skin has to spell out.
    assert!(mine.act("appearance.dark.accent", "teal"));
    assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
    assert_eq!(theirs.folder_skin().expect("on").name, "Northroom Remix");
    assert_eq!(theirs.dark.accent_color, "#009B9B");
    assert_eq!(theirs.dark.cta_color, mine.dark.cta_color);
    let palette = |settings: &Settings, mode| {
        let theme = crate::theme::derive(&settings.theme_of(mode).appearance(), mode);
        format!(
            "{:?}",
            crate::terminal::Palette::from_theme(&theme.expect("a theme"))
        )
    };
    for mode in MODES {
        assert_eq!(palette(&theirs, mode), palette(&mine, mode));
    }
}

#[test]
fn a_colour_theme_for_each_mode_goes_as_one() {
    let ((home, mut mine), (_friend, mut theirs)) = (person(), person());
    assert!(mine.act("appearance.light.preset", "github"));
    assert!(mine.act("appearance.dark.preset", "dracula"));
    assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
    let worn = theirs.folder_skin().expect("on");
    assert_eq!(worn.name, "GitHub + Dracula");
    assert_eq!(looks(&theirs), looks(&mine));
    // Another tile's theme can be sent while these are on.
    assert!(theirs
        .receive(&sent(&mine, &home, "nord"))
        .expect("received"));
    assert_eq!(theirs.skin, "nord");
}

#[test]
fn a_newer_file_keeps_what_the_receiver_changed_and_can_be_gone_back_from() {
    let ((home, mut mine), (friend, mut theirs)) = (person(), person());
    let described = |accent: &str| {
        format!(r##"{{ "name": "Work", "dark": {{ "accent": "{accent}", "idle": "#777777" }} }}"##)
    };
    make(&home, "Work.nrskin", &described("#3366FF"));
    assert!(mine.choose_skin("Work.nrskin"));
    assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
    assert!(theirs.act("appearance.dark.idle", "#888888"));
    let action = |settings: &Settings| {
        let mut customizing = settings.clone();
        customizing.act("appearance.view", "customize");
        let page = customizing.page("en");
        page.control(VERSION_ACTION).cloned()
    };
    assert_eq!(action(&theirs), None, "one version, nothing to go back to");

    make(&home, "Work.nrskin", &described("#22AA66"));
    assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
    assert_eq!(
        theirs.dark.accent_color, "#22AA66",
        "the maker's new colour"
    );
    assert_eq!(theirs.dark.idle, "#888888", "and the receiver's own");
    let titled = |settings: &Settings| match action(settings) {
        Some(Control::Button { title, .. }) => title,
        other => panic!("a way back, not {other:?}"),
    };
    assert_eq!(titled(&theirs), "Go back to 1");
    assert!(theirs.act(VERSION_ACTION, ""));
    assert_eq!(theirs.dark.accent_color, "#3366FF");
    assert_eq!(theirs.dark.idle, "#888888");
    assert_eq!(titled(&theirs), "Update to 2");
    assert!(theirs.act(VERSION_ACTION, ""));
    assert_eq!(theirs.dark.accent_color, "#22AA66");
    // What is in the file is the theme's folder and what the receiver changed, no more.
    theirs.save().expect("saved");
    let again = Settings::open(&friend.path().join("settings.json"));
    assert_eq!(looks(&again), looks(&theirs));
    assert_eq!(again.changes, theirs.changes);
    assert_eq!(again.changes.len(), 1);
}

#[test]
fn a_maker_s_changes_in_settings_go_out_as_the_next_version() {
    let ((home, mut mine), (_friend, mut theirs)) = (person(), person());
    make(&home, "Work.nrskin", r#"{ "name": "Work" }"#);
    assert!(mine.choose_skin("Work.nrskin"));
    assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
    let first = theirs.folder_skin().expect("on");
    assert!(mine.act("appearance.dark.accent-color", "#FF8800"));
    assert!(theirs.receive(&sent(&mine, &home, "")).expect("received"));
    let second = theirs.folder_skin().expect("on");
    assert_eq!((second.key(), second.version()), (first.key(), 2));
    assert_eq!(second.name, "Work", "its maker's own is no remix");
    assert_eq!(theirs.dark.accent_color, "#FF8800");
    assert_eq!(mine.changed(), 1, "still a change here");
}

#[test]
fn a_theme_that_is_gone_or_no_theme_changes_nothing() {
    let (home, mut mine) = person();
    let outbox = home.path().join("outbox");
    assert!(mine.send("Gone.nrskin", &outbox, "en").is_err());
    let before = mine.clone();
    assert!(mine.receive(&home.path().join("nothing.nrtheme")).is_err());
    assert_eq!(mine, before);
    assert!(!mine.act(VERSION_ACTION, ""), "Northroom has one version");
    assert_eq!(mine.changes, ByTheme::new());
    assert!(well_formed(&mine.dark.background));
}

#[test]
fn a_remix_changed_again_keeps_its_name() {
    assert_eq!(remixed("Ronin", "en"), "Ronin Remix");
    assert_eq!(remixed("Ronin Remix", "en"), "Ronin Remix");
}
