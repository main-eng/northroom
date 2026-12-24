use super::*;
use crate::remote::protocol::{parse_ask, Ask};
use crate::skin::{read, FILE, FOLDER};
use crate::Relock;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// How one computer looks. One in no folder keeps its look, as a check does.
#[derive(Clone, Default)]
pub(crate) struct Worn(Arc<Mutex<Settings>>);

impl Worn {
    pub(crate) fn kept_in(folder: &Path) -> Self {
        let settings = Settings::open(&folder.join("settings.json"));
        Self(Arc::new(Mutex::new(settings)))
    }

    /// The person puts the theme `id` on, at `since` or now.
    pub(crate) fn choose(&self, id: &str, since: Option<u64>) {
        let mut settings = self.0.relock();
        assert!(settings.choose_skin(id), "{id}");
        settings.touch();
        settings.since = since.unwrap_or(settings.since);
    }

    pub(crate) fn skin(&self) -> String {
        self.0.relock().skin.clone()
    }

    fn skins(&self) -> PathBuf {
        self.settings().skins_folder().unwrap()
    }

    /// The names in the folder of their themes, hidden ones among them.
    fn holds(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.skins()).into_iter().flatten();
        let name = |entry: std::fs::DirEntry| entry.file_name().into_string().unwrap();
        let mut names: Vec<String> = entries.flatten().map(name).collect();
        names.sort();
        names
    }

    /// They make the theme `name` of these files, or change it to be so.
    fn makes(&self, name: &str, described: &Value, files: &[(&str, &[u8])]) {
        let folder = self.skins().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for (file, holds) in files {
            let at = folder.join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, holds).unwrap();
        }
        std::fs::write(folder.join(FILE), described.to_string()).unwrap();
    }
}

impl Wearer for Worn {
    fn since(&self) -> u64 {
        self.0.relock().since
    }

    fn settings(&self) -> Settings {
        self.0.relock().clone()
    }

    fn follow(&self, changed: u64, appearance: Kept) {
        self.0.relock().follow(changed, appearance);
    }
}

/// Two computers and the link between them.
struct Two {
    _folder: tempfile::TempDir,
    here: Worn,
    there: Worn,
    links: [Exchange; 2],
    /// What was said, but for the parts of a theme.
    looks: usize,
}

impl Two {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let worn = |name: &str| {
            std::fs::create_dir_all(folder.path().join(name).join(FOLDER)).unwrap();
            Worn::kept_in(&folder.path().join(name))
        };
        Self {
            here: worn("here"),
            there: worn("there"),
            _folder: folder,
            links: Default::default(),
            looks: 0,
        }
    }

    /// Both say what the other does not know, until neither has anything to say.
    fn talk(&mut self) {
        let sides = [self.here.clone(), self.there.clone()];
        let mut on_its_way: Vec<(usize, Alike)> = Vec::new();
        loop {
            for side in [0, 1] {
                let look = self.links[side].says(&sides[side]);
                self.looks += usize::from(look.is_some());
                on_its_way.extend(look.map(|look| (1 - side, look)));
            }
            if on_its_way.is_empty() {
                return;
            }
            let (to, said) = on_its_way.remove(0);
            // As it goes over the link.
            let written = serde_json::to_vec(&Ask::Alike(said)).unwrap();
            let Some(Ask::Alike(said)) = parse_ask(&written) else {
                panic!("it is not read back");
            };
            let heard = self.links[to].hears(said, &sides[to]);
            if let Some((changed, appearance)) = heard.follow {
                sides[to].follow(changed, appearance);
            }
            on_its_way.extend(heard.say.map(|say| (1 - to, say)));
        }
    }

    fn look_the_same(&self) {
        let (here, there) = (self.here.settings(), self.there.settings());
        assert_eq!(here.kept(), there.kept());
        assert_eq!((here.light, here.dark), (there.light, there.dark));
    }
}

#[test]
fn both_show_the_look_that_was_changed_last_wherever_that_was() {
    let mut two = Two::new();
    two.talk();
    assert_eq!(two.looks, 0, "nobody ever chose one");

    // Each had its own before they were linked.
    two.here.choose("nord", Some(5));
    two.there.choose("dracula", Some(9));
    two.talk();
    assert_eq!(two.here.skin(), "dracula");
    two.look_the_same();

    two.here.choose("ayu", None);
    two.talk();
    assert_eq!(two.there.skin(), "ayu");
    two.there.choose("sage", None);
    two.talk();
    assert_eq!(two.here.skin(), "sage");
    two.look_the_same();
    let said = two.looks;
    two.talk();
    assert_eq!(two.looks, said, "and is said once");
}

#[test]
fn a_theme_of_the_person_s_own_goes_along_and_so_does_what_they_change_of_it() {
    let mut two = Two::new();
    let picture: Vec<u8> = (0..1_300_000_u32).map(|at| (at % 251) as u8).collect();
    let described = json!({ "id": "harbour-1", "name": "Harbour" });
    let files: [(&str, &[u8]); 2] = [("art/sea.png", &picture), ("empty.txt", b"")];
    two.here.makes("Harbour.nrskin", &described, &files);
    two.here.choose("Harbour.nrskin", None);
    two.talk();
    two.look_the_same();
    assert_eq!(two.there.holds(), [".shares.json", "Harbour.nrskin"]);
    let arrived = two.there.skins().join("Harbour.nrskin");
    assert_eq!(std::fs::read(arrived.join("art/sea.png")).unwrap(), picture);
    assert_eq!(read(&arrived).unwrap().described.id, "harbour-1");

    // Changed on the other computer, it comes back and takes the place of the one here.
    let darker = json!({ "id": "harbour-1", "name": "Harbour", "dark": { "accent": "#ff8800" } });
    two.there.makes("Harbour.nrskin", &darker, &[]);
    two.there.choose("Harbour.nrskin", None);
    two.talk();
    assert_eq!(two.here.settings().dark.accent_color, "#ff8800");
    assert_eq!(two.here.skin(), "Harbour 2.nrskin");
    assert_eq!(
        two.here.holds(),
        [".previous", ".shares.json", "Harbour 2.nrskin"]
    );
    let before = two.here.skins().join(".previous/Harbour.nrskin");
    assert!(before.join("art/sea.png").exists(), "kept until the next");

    // By now each calls it something else, and nothing is sent again.
    two.here.choose("nord", None);
    two.talk();
    two.here.choose("Harbour 2.nrskin", None);
    two.talk();
    assert_eq!(two.there.skin(), "Harbour.nrskin");
    assert_eq!(two.there.holds(), [".shares.json", "Harbour.nrskin"]);
}

/// Another moment than any before it, as a file's date and a change of the look say it.
fn later() {
    std::thread::sleep(std::time::Duration::from_millis(5));
}

#[test]
fn a_theme_an_agent_changed_since_is_not_taken_back_to_what_it_was() {
    let mut two = Two::new();
    let accent = |accent: &str| json!({ "id": "own-1", "dark": { "accent": accent } });
    two.here.makes("Own.nrskin", &accent("#111111"), &[]);
    two.here.choose("Own.nrskin", None);
    two.talk();

    // Its files change there, and then the look here, which still has them as they were.
    later();
    two.there.makes("Own.nrskin", &accent("#222222"), &[]);
    two.here.choose("Own.nrskin", None);
    two.talk();
    for worn in [&two.here, &two.there] {
        assert_eq!(worn.settings().dark.accent_color, "#222222");
    }

    // One still on its way as the look is changed here does not take the place of what is here.
    later();
    let there = two.there.skin();
    two.there.makes(&there, &accent("#333333"), &[]);
    two.there.choose(&there, None);
    let look = two.links[1].says(&two.there).unwrap();
    let wants = two.links[0].hears(look, &two.here).say.unwrap();
    let part = two.links[1].hears(wants, &two.there).say.unwrap();
    let here = two.here.skin();
    later();
    two.here.makes(&here, &accent("#444444"), &[]);
    two.here.choose(&here, None);
    let heard = two.links[0].hears(part, &two.here);
    assert!(heard.say.is_none() && heard.follow.is_none());
    two.talk();
    for worn in [&two.here, &two.there] {
        assert_eq!(worn.settings().dark.accent_color, "#444444");
    }
}

#[test]
fn a_theme_with_no_id_whose_name_is_another_s_there_keeps_what_was_changed_of_it() {
    let mut two = Two::new();
    let other = json!({ "id": "other-1", "name": "Another" });
    two.there.makes("Mine.nrskin", &other, &[]);
    two.here
        .makes("Mine.nrskin", &json!({}), &[("a.txt", b"a")]);
    let changes = json!({ "Mine.nrskin": { "dark": { "accentColor": "#ff0000" } } });
    let look = json!({ "skin": "Mine.nrskin", "changes": changes });
    two.here.follow(3, look.as_object().unwrap().clone());
    assert_eq!(two.here.settings().changes.len(), 1);

    two.talk();
    assert_eq!(two.there.skin(), "Mine 2.nrskin");
    let changed = two.there.settings().changes;
    assert_eq!(changed.keys().collect::<Vec<_>>(), ["Mine 2.nrskin"]);
    assert!(two.there.skins().join("Mine.nrskin").exists());
    // Told back, it is the one that is here already.
    two.there.choose("Mine 2.nrskin", None);
    two.talk();
    assert_eq!(two.here.skin(), "Mine.nrskin");
    assert_eq!(two.here.holds(), ["Mine.nrskin"]);
}

/// The theme on `worn`'s computer, as it tells of it.
fn told(worn: &Worn) -> Made {
    let settings = worn.settings();
    made(&worn.skins(), &settings.folder_skin().unwrap()).unwrap()
}

#[test]
fn someone_else_s_theme_that_was_changed_by_hand_is_known_for_that_there_too() {
    let mut two = Two::new();
    let theirs = |accent: &str| json!({ "id": "theirs-1", "dark": { "accent": accent } });
    let put_in_the_ledger = |came: &str| {
        let came = json!({ "Theirs.nrskin": came });
        let ledger = json!({ "received": { "theirs-1": { "came": came } } });
        std::fs::write(two.here.skins().join(".shares.json"), ledger.to_string()).unwrap();
    };
    two.here.makes("Theirs.nrskin", &theirs("#111111"), &[]);
    two.here.choose("Theirs.nrskin", None);
    let came = told(&two.here).content;
    put_in_the_ledger(&came);
    two.here.makes("Theirs.nrskin", &theirs("#222222"), &[]);

    two.talk();
    let there = told(&two.there);
    assert!(there.received);
    assert_ne!(there.content, came);
    assert_eq!(there.came, Some(came));
    assert_eq!(there, told(&two.here));
}

#[cfg(unix)]
#[test]
fn a_theme_that_can_t_be_kept_in_the_record_leaves_the_one_there_was() {
    let mut two = Two::new();
    let theme = |accent: &str| json!({ "id": "own-1", "dark": { "accent": accent } });
    two.there.makes("Own.nrskin", &theme("#111111"), &[]);
    // A folder in the record's place can't be written over.
    let record = two.there.skins().join(".shares.json");
    std::fs::create_dir_all(record.join("in the way")).unwrap();
    later();
    two.here.makes("Own.nrskin", &theme("#222222"), &[]);
    two.here.choose("Own.nrskin", None);

    two.talk();
    let kept = two.there.skins().join("Own.nrskin").join(FILE);
    assert!(std::fs::read_to_string(kept).unwrap().contains("#111111"));
    let names = two.there.holds();
    assert!(
        names.iter().all(|name| !name.contains("installing")),
        "{names:?}"
    );
    assert_eq!(
        names
            .iter()
            .filter(|name| name.ends_with(".nrskin"))
            .count(),
        1
    );
}

#[test]
fn a_look_this_version_can_t_show_or_that_changed_again_on_its_way_is_not_put_on() {
    let mut two = Two::new();
    two.here.choose("nord", Some(3));
    let theirs = |skin: &str, theme: Option<Made>, changed: u64| Alike::Look {
        changed,
        appearance: json!({ "skin": skin }).as_object().unwrap().clone(),
        theme,
    };
    let later = theirs("a-theme-of-2030", None, 7);
    let heard = two.links[0].hears(later, &two.here);
    assert!(heard.say.is_none() && heard.follow.is_none());

    let own = || Made {
        key: "own-1".to_owned(),
        name: "Own".to_owned(),
        content: "0".repeat(64),
        changed: 1,
        received: false,
        came: None,
    };
    let heard = two.links[0].hears(theirs("Own.nrskin", Some(own()), 8), &two.here);
    let at = At::default();
    let wants = Alike::Wants {
        key: "own-1".to_owned(),
        at,
    };
    assert_eq!(heard.say, Some(wants));
    assert_eq!(two.here.holds().len(), 1, "a folder it is put together in");
    let heard = two.links[0].hears(theirs("ayu", None, 9), &two.here);
    assert_eq!(heard.follow.unwrap().0, 9);
    let part = |file: &str| Alike::Part {
        key: "own-1".to_owned(),
        at,
        file: file.to_owned(),
        data: String::new(),
        next: None,
    };
    let heard = two.links[0].hears(part("a.txt"), &two.here);
    assert!(heard.say.is_none() && heard.follow.is_none());
    assert_eq!(two.here.holds(), Vec::<String>::new(), "nothing is left");

    // One that is not what it said it was, or that would leave its folder, is dropped.
    for file in ["a.txt", "../../a.txt"] {
        two.links[0].hears(theirs("Own.nrskin", Some(own()), 10), &two.here);
        let heard = two.links[0].hears(part(file), &two.here);
        assert!(heard.say.is_none() && heard.follow.is_none());
        assert_eq!(two.here.holds(), Vec::<String>::new());
    }
}
