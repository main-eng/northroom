use super::*;
use crate::columns::Opening;
use crate::workspace::Workspace;
use std::fs;

fn tab(name: &str, opened: u64) -> SharedTab {
    SharedTab {
        shows: Shows::File(PathBuf::from(name)),
        opened,
        waits: false,
    }
}

fn row(names: &str) -> Vec<SharedTab> {
    names.split_whitespace().map(|name| tab(name, 1)).collect()
}

fn names(row: &[SharedTab]) -> String {
    let names = row.iter().map(|tab| match &tab.shows {
        Shows::File(path) => path.display().to_string(),
        Shows::Session(id) => id.clone(),
    });
    names.collect::<Vec<_>>().join(" ")
}

#[test]
fn what_each_computer_did_to_the_row_is_done_to_both() {
    // The row both had, as it is now here and there, and what comes of it.
    for (was, now, theirs, both) in [
        ("a b c", "a b c", "a b c", "a b c"),
        ("a b c", "a c", "a b c", "a c"),
        ("a b c", "a b c", "a c", "a c"),
        // An agent opens `x` there at the moment `b` is closed here.
        ("a b c", "a c", "a x b c", "a x c"),
        ("a b", "a y b", "a x b", "a y x b"),
        ("a b c", "c a b", "a b x c", "c a x b"),
        ("a b c", "a b c", "c b a", "c b a"),
        ("a b", "", "a b x", "x"),
        // They never had the same: all of both.
        ("", "a b", "b c", "a b c"),
        ("", "", "a b", "a b"),
    ] {
        let merged = merge(&row(was), &row(now), &row(theirs));
        assert_eq!(names(&merged), both, "{was} / {now} / {theirs}");
        // Done again, as when the answer was lost with a link, it changes nothing.
        let again = merge(&row(was), &row(now), &merged);
        assert_eq!(names(&again), both, "again: {was} / {now} / {theirs}");
    }
}

#[test]
fn a_tab_closed_here_stays_when_it_was_opened_there_again_since() {
    let was = [tab("a", 5), tab("b", 5)];
    let opened_again = SharedTab {
        waits: true,
        ..tab("b", 6)
    };
    let theirs = [tab("a", 5), opened_again.clone()];
    assert_eq!(merge(&was, &was[..1], &theirs), theirs);
    // One that waits is seen once the person has been to it on either computer, and waits again
    // when something new is opened in it.
    let seen = [tab("a", 5), tab("b", 6)];
    assert_eq!(merge(&theirs, &seen, &theirs), seen);
    let newer = SharedTab {
        opened: 7,
        ..opened_again
    };
    let newer = [tab("a", 5), newer];
    assert_eq!(merge(&theirs, &seen, &newer), newer);
}

#[test]
fn a_tab_of_a_kind_not_known_here_is_passed_over() {
    #[derive(serde::Deserialize)]
    struct Said {
        #[serde(deserialize_with = "read_tabs")]
        tabs: Vec<SharedTab>,
    }
    let said = r#"{"tabs":[{"file":"/d/A.md","opened":3,"waits":true},{"hologram":"x"},{"session":"s1"}]}"#;
    let said: Said = serde_json::from_str(said).expect("a row");
    assert_eq!(names(&said.tabs), "/d/A.md s1");
    assert_eq!((said.tabs[0].opened, said.tabs[0].waits), (3, true));
}

/// A drive of four files, of the computer with the key `of`, or of this one.
struct Window {
    folder: tempfile::TempDir,
    columns: Columns,
}

impl Window {
    fn new(of: Option<&str>) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        for name in ["A.md", "B.md", "C.md", "D.md"] {
            fs::create_dir_all(folder.path().join("Drive")).expect("the drive");
            fs::write(folder.path().join("Drive").join(name), name).expect("a file");
        }
        let columns = Self::opened(&folder, of);
        Self { folder, columns }
    }

    fn opened(folder: &tempfile::TempDir, of: Option<&str>) -> Columns {
        let kept = folder.path().join("Kept");
        let drive = Workspace::open(&folder.path().join("Drive"), &kept).expect("it opens");
        let mut columns = Columns::open(drive).expect("columns");
        if let Some(key) = of {
            columns.is_of(key);
        }
        columns
    }

    /// Quits and starts again.
    fn relaunches(&mut self, of: Option<&str>) {
        self.columns.keep_tabs();
        self.crashes(of);
    }

    /// Ends with nothing kept at the end, as in a crash or the system's own restart, and starts
    /// again.
    fn crashes(&mut self, of: Option<&str>) {
        self.columns = Self::opened(&self.folder, of);
    }

    fn path(&self, name: &str) -> PathBuf {
        let path = self.folder.path().join("Drive").join(name);
        path.canonicalize().unwrap_or(path)
    }

    fn opens(&mut self, name: &str, opening: Opening) {
        let path = self.path(name);
        self.columns
            .open_from_outside(&path, opening)
            .expect("it opens");
    }

    fn closes(&mut self, name: &str) {
        let at = self.at(name);
        self.columns.close_tab(at);
    }

    fn goes_to(&mut self, name: &str) {
        let at = self.at(name);
        self.columns.select_tab(at);
    }

    fn at(&self, name: &str) -> usize {
        let titles = self.titles();
        let at = titles.iter().position(|title| *title == name[..1]);
        at.expect("it has a tab")
    }

    fn titles(&self) -> Vec<String> {
        let tabs = 0..self.columns.tab_count();
        tabs.map(|at| self.columns.tab_title(at)).collect()
    }

    /// The names of the tabs, a dot after each that shows one, and the one in use in brackets.
    fn shows(&self) -> String {
        let titles = self.titles();
        let tabs = titles.iter().enumerate().map(|(at, title)| {
            let dot = if self.columns.tab_unseen(at) { "." } else { "" };
            match self.columns.active_tab() == Some(at) {
                true => format!("[{title}]{dot}"),
                false => format!("{title}{dot}"),
            }
        });
        tabs.collect::<Vec<_>>().join(" ")
    }
}

/// The drive of one computer, and the window of another that shows it.
struct Two {
    there: Window,
    here: Window,
}

const KEY: &str = "ab12";

impl Two {
    fn new() -> Self {
        Self {
            there: Window::new(None),
            here: Window::new(Some(KEY)),
        }
    }

    /// `row` of one window as the other names its files.
    fn carried(row: Vec<SharedTab>, to: &Window) -> Vec<SharedTab> {
        let place = |path: &Path| Some(to.path(path.file_name()?.to_str()?));
        let tabs = row.into_iter();
        tabs.filter_map(|tab| tab.placed(place)).collect()
    }

    /// What is said while there is a link, until neither has anything to say.
    fn meet(&mut self) {
        let mut answered = None;
        for _ in 0..4 {
            let tabs = Self::carried(self.there.columns.tabs_to_tell(), &self.here);
            let told = TabsTold { answered, tabs };
            self.here.columns.meet_tabs(told, |_| true);
            let Some((was, now)) = self.here.columns.tabs_to_ask(|_| true) else {
                return;
            };
            let ask = [was, now.clone()].map(|row| Self::carried(row, &self.there));
            let [was, asked] = ask;
            self.there.columns.take_tabs(was, asked);
            answered = Some(now);
        }
        panic!(
            "they never agree: {} / {}",
            self.there.shows(),
            self.here.shows()
        );
    }
}

#[test]
fn a_page_an_agent_opened_with_no_link_is_there_at_the_next() {
    let mut two = Two::new();
    two.here.opens("A.md", Opening::Front);
    two.meet();
    assert_eq!(two.there.shows(), "A");

    // The other computer is asleep. The agent opens two pages, and the person closes one tab and
    // opens another before the link is back.
    two.there.opens("B.md", Opening::Behind);
    two.there.opens("C.md", Opening::Behind);
    two.here.closes("A.md");
    two.here.opens("D.md", Opening::Front);
    two.meet();
    assert_eq!(two.here.shows(), "[D] C. B.");
    assert_eq!(two.there.shows(), "D C. B.");

    // Read and closed here, it is so there. The dot went with the first look.
    two.here.goes_to("B.md");
    two.meet();
    assert_eq!(two.there.shows(), "D C. B");
    two.here.closes("B.md");
    two.meet();
    assert_eq!(
        two.here.shows(),
        "D [C]",
        "its neighbour came into use, so it is seen"
    );
    assert_eq!(two.there.shows(), "D C");
}

#[test]
fn what_was_done_with_no_link_is_done_there_though_both_restarted_meanwhile() {
    let mut two = Two::new();
    for name in ["A.md", "B.md", "C.md"] {
        two.there.opens(name, Opening::Behind);
    }
    two.meet();
    assert_eq!(two.here.shows(), "A. C. B.");
    two.here.closes("C.md");
    two.here.relaunches(Some(KEY));
    two.there.opens("D.md", Opening::Behind);
    two.there.relaunches(None);
    two.meet();
    assert_eq!(two.here.shows(), "A. D. B.");
    assert_eq!(two.there.shows(), "A. D. B.");
}

#[test]
fn a_tab_whose_file_is_away_for_a_moment_is_not_closed_there() {
    let mut two = Two::new();
    two.there.opens("A.md", Opening::Behind);
    two.there.opens("B.md", Opening::Behind);
    two.meet();
    let page = two.here.path("A.md");
    fs::remove_file(&page).expect("away");
    two.here.columns.refresh().expect("listed");
    assert_eq!(two.here.shows(), "B.");
    two.meet();
    assert_eq!(two.there.shows(), "A. B.", "nobody closed it");
    fs::write(&page, "written anew").expect("back");
    two.meet();
    assert_eq!(two.here.shows(), "A. B.");

    // It is back before the tabs are looked at, and then away as this computer starts.
    fs::remove_file(&page).expect("away");
    two.here.columns.refresh().expect("listed");
    fs::write(&page, "once more").expect("back");
    two.meet();
    assert_eq!(two.there.shows(), "A. B.", "nobody closed it");
    fs::remove_file(&page).expect("away");
    two.here.relaunches(Some(KEY));
    fs::write(&page, "and again").expect("back");
    two.meet();
    assert_eq!(two.there.shows(), "A. B.", "nobody closed it");
    assert_eq!(two.here.shows(), "A. B.");
}

#[test]
fn a_crash_of_either_computer_opens_and_closes_no_tab() {
    let mut two = Two::new();
    two.there.opens("A.md", Opening::Behind);
    two.there.opens("B.md", Opening::Behind);
    two.there.crashes(None);
    two.meet();
    assert_eq!(two.here.shows(), "A. B.");
    two.there.crashes(None);
    two.here.crashes(Some(KEY));
    two.here.closes("A.md");
    two.here.columns.tabs_changed();
    two.here.crashes(Some(KEY));
    two.meet();
    assert_eq!(two.there.shows(), "B.");
    two.there.opens("C.md", Opening::Front);
    two.there.closes("B.md");
    two.there.columns.tabs_changed();
    two.there.crashes(None);
    two.meet();
    assert_eq!(two.here.shows(), "C");
}

#[test]
fn a_session_that_computer_lists_no_more_while_it_quits_keeps_its_tab_there() {
    let far = Elsewhere {
        computer: KEY.to_owned(),
        session: "s1".to_owned(),
    };
    let mut here = Window::new(Some(KEY));
    let told = vec![SharedTab {
        shows: Shows::Session(far.id()),
        ..tab("", 5)
    }];
    let meets = |here: &mut Window| {
        here.columns.list_far_session(&far, "Doors");
        let tabs = told.clone();
        let told = TabsTold {
            answered: None,
            tabs,
        };
        here.columns.meet_tabs(told, |_| true);
        assert_eq!(here.shows(), "Doors");
    };
    meets(&mut here);
    here.columns.session_ended_there(&far.id());
    assert_eq!(here.shows(), "");
    assert_eq!(here.columns.tabs_to_ask(|_| true), None, "nobody closed it");
    // That computer is back, with its sessions. This time the person ends it, here.
    meets(&mut here);
    here.columns.end_session(&far.id());
    let asked = here.columns.tabs_to_ask(|_| true);
    assert_eq!(asked, Some((told.clone(), Vec::new())));
    // That computer has not heard yet, and says its tabs as they were.
    let tabs = told.clone();
    let told = TabsTold {
        answered: None,
        tabs,
    };
    here.columns.meet_tabs(told, |_| true);
    assert_eq!(here.shows(), "", "it does not come back");
}

#[test]
fn a_tab_closed_before_the_other_computer_answered_stays_closed() {
    let mut two = Two::new();
    two.here.opens("A.md", Opening::Front);
    two.meet_once(|here| here.closes("A.md"));
    two.meet();
    let shown = (two.here.shows(), two.there.shows());
    assert_eq!(shown, (String::new(), String::new()));
}

#[test]
fn a_tab_closed_on_the_other_computer_goes_wherever_it_shows_and_is_not_for_reopening_here() {
    let mut two = Two::new();
    // Two tabs there show A: in one of them it was gone back to.
    two.there.opens("A.md", Opening::Front);
    let page = two.there.path("B.md");
    two.there.columns.go_to_path(&page).expect("it opens");
    two.there.opens("A.md", Opening::Front);
    two.there.goes_to("B.md");
    two.there.columns.go_back();
    assert_eq!(two.there.shows(), "[A] A");
    two.meet();
    assert_eq!(two.here.shows(), "A");
    two.here.closes("A.md");
    two.meet();
    let shown = (two.here.shows(), two.there.shows());
    assert_eq!(shown, (String::new(), String::new()));
    assert!(two.here.columns.can_reopen_closed_tab());
    assert!(!two.there.columns.can_reopen_closed_tab());
}

/// Windows lets few people make a link.
#[cfg(unix)]
#[test]
fn what_is_opened_by_a_link_in_the_drive_is_closed_by_it_too() {
    use std::os::unix::fs::symlink;
    let mut there = Window::new(None);
    let drive = there.folder.path().join("Drive");
    fs::create_dir_all(drive.join("Films")).expect("a folder");
    fs::write(drive.join("Films").join("E.md"), "E").expect("a file");
    symlink(drive.join("Films"), drive.join("Linked")).expect("a linked folder");
    symlink(drive.join("B.md"), drive.join("Link.md")).expect("a linked file");
    // `Window::path` would follow a link.
    let listed = there.path("A.md");
    let at = |name: &str| listed.with_file_name(name);
    for (link, opens) in [
        // A linked file is listed by its own name, and one in a linked folder is the one in the
        // folder that leads to.
        (at("Link.md"), at("Link.md")),
        (at("Linked").join("E.md"), at("Films").join("E.md")),
    ] {
        let [link, opens] = [link, opens].map(|path| SharedTab {
            shows: Shows::File(path),
            ..tab("", 0)
        });
        there.columns.take_tabs(Vec::new(), vec![link.clone()]);
        let told = there.columns.tabs_to_tell();
        assert_eq!(names(&told), names(&[opens]));
        // The other computer has it as it was told, and by the name it knows.
        let had = SharedTab {
            shows: link.shows,
            ..told[0].clone()
        };
        there.columns.take_tabs(vec![had], Vec::new());
        assert_eq!(there.columns.tabs_to_tell(), []);
    }
}

#[test]
fn a_file_not_there_yet_keeps_its_tab_here_and_is_shared_once_it_is() {
    let mut two = Two::new();
    let new = two.here.path("A.md").with_file_name("New.md");
    fs::write(&new, "begun here").expect("a file");
    two.here.opens("New.md", Opening::Front);
    let is_there = |_: &Shows| false;
    assert_eq!(two.here.columns.tabs_to_ask(is_there), None);
    // Asked for all the same, the other computer can't take it, and the tab stays.
    two.meet_once(|_| ());
    assert_eq!(
        (two.here.shows(), two.there.shows()),
        ("[New]".into(), String::new())
    );
    fs::write(
        two.there.path("A.md").with_file_name("New.md"),
        "begun here",
    )
    .expect("sent");
    two.meet();
    assert_eq!(
        (two.here.shows(), two.there.shows()),
        ("[New]".into(), "New".into())
    );
}

impl Two {
    /// The other computer is asked once and answers, which is heard of after `meanwhile`.
    fn meet_once(&mut self, meanwhile: impl FnOnce(&mut Window)) {
        let (was, now) = self.here.columns.tabs_to_ask(|_| true).expect("the tab");
        let asked = Self::carried(now.clone(), &self.there);
        self.there.columns.take_tabs(was, asked);
        meanwhile(&mut self.here);
        let tabs = Self::carried(self.there.columns.tabs_to_tell(), &self.here);
        let answered = Some(now);
        self.here
            .columns
            .meet_tabs(TabsTold { answered, tabs }, |_| false);
    }
}

#[test]
fn the_tab_in_use_stays_in_use_while_the_row_changes_round_it() {
    let mut two = Two::new();
    for name in ["A.md", "B.md", "C.md"] {
        two.there.opens(name, Opening::Front);
    }
    two.meet();
    assert_eq!(
        (two.there.shows(), two.here.shows()),
        ("A B [C]".into(), "A B C".into())
    );
    two.here.goes_to("B.md");
    // Settings is this window's own: it is not told of, and keeps its place.
    two.here.columns.open_settings_tab();
    two.here.goes_to("B.md");
    two.there.columns.move_tab(2, 0);
    two.there.opens("D.md", Opening::Behind);
    two.meet();
    assert_eq!(two.there.shows(), "[C] D. A B");
    assert_eq!(two.here.shows(), "C D.  A [B]");
    // What is opened again in the tab that is in use there waits here, and shows no dot there.
    two.there.opens("C.md", Opening::Behind);
    two.meet();
    assert_eq!(two.there.shows(), "[C] D. A B");
    assert!(two.here.shows().starts_with("C. D."));
    // The neighbour that comes into use there as its tab is closed from here was not looked at.
    two.here.closes("C.md");
    two.meet();
    assert!(two.here.shows().starts_with("D."), "{}", two.here.shows());
}
