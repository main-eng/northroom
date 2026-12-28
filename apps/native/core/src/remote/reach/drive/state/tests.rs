use super::*;
use crate::remote::folders::listed;
use crate::remote::logs::packed;
use crate::remote::protocol::{Arrange, Piece, Wrote};
use crate::remote::run::{arrange_in, read_piece, write_piece, Taken};
use crate::remote::service::Ends;
use crate::workspace::{trash_into, Workspace};
use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR};

/// The other computer: a folder, read, written and arranged as the app there does it, and a
/// link that carries what each side asks and is told, or that is down.
struct Both {
    _folders: [tempfile::TempDir; 3],
    there: PathBuf,
    /// The changes asked for on this link, as the host counts them.
    arranged: u64,
    in_view: Vec<String>,
    state: State,
    asked: Vec<Ask>,
    taken: Taken,
}

/// `path` as that computer says it: with `/` between its names, also where it is written otherwise.
fn said(path: &Path) -> String {
    path.to_str().unwrap().replace(MAIN_SEPARATOR, "/")
}

/// The path that is `said`, as that computer reads it.
fn meant(said: &str) -> PathBuf {
    PathBuf::from(said.replace('/', MAIN_SEPARATOR_STR))
}

impl Both {
    fn new(files: &[(&str, &str)]) -> Self {
        let folders = [(); 3].map(|()| tempfile::tempdir().unwrap());
        let there = folders[0].path().canonicalize().unwrap();
        for (name, words) in files {
            let path = there.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, words).unwrap();
        }
        let state = State::open(folders[1].path().to_owned(), "Laptop".to_owned());
        let mut both = Self {
            _folders: folders,
            there,
            arranged: 0,
            in_view: Vec::new(),
            state,
            asked: Vec::new(),
            taken: Vec::new(),
        };
        both.connect();
        both
    }

    fn connect(&mut self) {
        self.arranged = 0;
        self.state.link_came();
        self.settle();
    }

    fn here(&self, name: &str) -> PathBuf {
        self.state.places.drive().join(name)
    }

    fn path(&self, name: &str) -> String {
        said(&self.there.join(name))
    }

    fn view(&mut self, folders: &[&str], files: &[&str]) {
        let here =
            |names: &[&str]| -> Vec<PathBuf> { names.iter().map(|name| self.here(name)).collect() };
        let (folders, files) = (here(folders), here(files));
        self.state.view(&folders, &files);
        self.settle();
    }

    /// The other computer says what is in view there, and all that is asked is answered, until
    /// neither side has anything to say.
    fn settle(&mut self) {
        for _ in 0..20 {
            self.state.look_again();
            self.answer();
            self.list();
            if self.state.asks.is_empty() {
                return;
            }
        }
        panic!("the two never settle: {:?}", self.state.asks);
    }

    fn answer(&mut self) {
        while !self.state.asks.is_empty() {
            for ask in std::mem::take(&mut self.state.asks) {
                self.asked.push(ask.clone());
                self.do_there(ask);
            }
        }
    }

    fn do_there(&mut self, ask: Ask) {
        match ask {
            Ask::Folders { folders } => self.in_view = folders,
            Ask::Read {
                file, from, length, ..
            } => match read_piece(&meant(&file), from, length) {
                Ok(Piece {
                    size,
                    changed,
                    bytes,
                }) => {
                    let changed = changed.unwrap();
                    let data = crate::remote::bytes::written(&bytes);
                    self.state
                        .bytes(&file, from, Stamp { size, changed }, &data);
                }
                Err(_) => self.state.no_file(&file),
            },
            Ask::Write {
                file,
                from,
                data,
                last,
                was,
                new,
            } => {
                let bytes = crate::remote::bytes::read(&data).unwrap();
                let ends = last.then_some(Ends { was, new });
                self.arranged += u64::from(last);
                if !meant(&file).starts_with(&self.there) {
                    return self.state.no_file(&file);
                }
                match write_piece(&meant(&file), 1, from, &bytes, ends) {
                    Ok(Wrote::More) => {}
                    Ok(Wrote::Done(now)) => self.state.written(&file, now),
                    Ok(Wrote::Kept(now)) => self.state.kept(&file, now),
                    Err(_) => self.state.no_file(&file),
                }
            }
            Ask::Arrange { token, change } => {
                let mut workspace = Workspace::open(&self.there, self._folders[2].path()).unwrap();
                workspace.set_trash(trash_into(self._folders[2].path().join("trash")));
                let made = arrange_in(&mut workspace, &mut self.taken, &change).is_ok();
                self.arranged += 1;
                self.state.answered(&token, made);
            }
            Ask::Find { path } => match std::fs::metadata(meant(&path)) {
                Ok(details) => self.state.found(&path, Stamp::of_details(&details)),
                Err(_) => self.state.not_found(path),
            },
            other => panic!("not asked of a drive: {other:?}"),
        }
    }

    fn list(&mut self) {
        for folder in self.in_view.clone() {
            let path = match folder.is_empty() {
                true => self.there.clone(),
                false => meant(&folder),
            };
            match listed(&path) {
                Some(holds) => {
                    let data = packed(&serde_json::to_vec(&holds).unwrap());
                    self.state.listing(folder, &said(&path), &data);
                }
                None => self.state.no_listing(&folder),
            }
        }
        self.state.all_listed(self.arranged);
    }

    /// The names here, a folder's with a slash and a stand-in's in brackets.
    fn names(&self, folder: &str) -> Vec<String> {
        let folder = self.here(folder);
        let mut names: Vec<String> = names_in(&folder)
            .into_iter()
            .map(|name| match Here::at(&folder.join(&name)) {
                Here::Folder => format!("{name}/"),
                Here::Away(_) => format!("[{name}]"),
                _ => name,
            })
            .collect();
        names.sort();
        names
    }

    /// As the app moves a file, or puts one in the trash: returns where it waits.
    fn moves(&mut self, from: &str, to: &str) {
        let (from, to) = (self.here(from), self.here(to));
        std::fs::rename(&from, &to).unwrap();
        self.state.moved_here(&from, &to);
    }

    fn trashes(&mut self, name: &str) -> PathBuf {
        let here = self.here(name);
        let landed = self.state.places.trashed(&here).unwrap();
        std::fs::rename(&here, &landed).unwrap();
        self.state.trashed_here(&here, landed.clone());
        landed
    }

    fn take(&mut self, name: &str) -> String {
        let path = self.path(name);
        self.state.want(&path);
        self.settle();
        std::fs::read_to_string(self.here(name)).unwrap()
    }
}

/// Another moment than any before it, as a file's date says it.
fn later() {
    std::thread::sleep(Duration::from_millis(5));
}

#[test]
fn a_file_stands_in_until_it_is_wanted_and_is_then_the_same_file_whole() {
    let mut both = Both::new(&[("Notes.md", "# Hello\n"), ("site/index.html", "<p>")]);
    assert_eq!(both.names(""), ["[Notes.md]", "site/"]);
    assert_eq!(both.names("site"), Vec::<String>::new(), "not in view");
    let here = both.here("Notes.md");
    let before = std::fs::metadata(&here).unwrap();
    assert!(is_stand_in(&before));
    // One on Windows has no size, and is emptied and marked, not closed to its owner.
    #[cfg(unix)]
    {
        assert_eq!(before.len(), 8);
        assert!(std::fs::read(&here).is_err(), "it says nothing false");
    }

    assert_eq!(both.take("Notes.md"), "# Hello\n");
    let after = std::fs::metadata(&here).unwrap();
    assert!(!is_stand_in(&after));
    // On Windows the copy takes its place.
    #[cfg(unix)]
    assert_eq!(
        crate::drive::file_stat::identity(&here, &before),
        crate::drive::file_stat::identity(&here, &after)
    );
    assert_eq!(Stamp::of(&here), Stamp::of(&both.there.join("Notes.md")));
    both.view(&["site"], &[]);
    assert_eq!(both.names("site"), ["[index.html]"]);
}

#[test]
fn what_changes_there_changes_here_and_what_goes_there_goes() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b"), ("Old/deep/c.md", "c")]);
    both.view(&["Old", "Old/deep"], &[]);
    let copied = Instant::now();
    both.take("a.md");
    both.take("Old/deep/c.md");
    later();
    std::fs::write(both.there.join("a.md"), "two!").unwrap();
    std::fs::write(both.there.join("new.md"), "n").unwrap();
    std::fs::remove_file(both.there.join("b.md")).unwrap();
    std::fs::remove_dir_all(both.there.join("Old")).unwrap();
    both.settle();
    assert_eq!(both.names(""), ["[new.md]", "a.md"]);
    // A file that was copied a moment ago is left to rest, and then follows.
    let read = |both: &Both| std::fs::read_to_string(both.here("a.md")).unwrap();
    let (reads, rested) = (read(&both), both.state.has_rested());
    // On a busy computer that moment may be over by now.
    if copied.elapsed() < RESTS_FOR {
        assert_eq!((reads.as_str(), rested), ("one", false));
    }
    std::thread::sleep(RESTS_FOR);
    assert!(both.state.has_rested());
    both.settle();
    assert_eq!(read(&both), "two!");
}

#[test]
fn what_is_saved_made_or_dropped_here_goes_there() {
    let mut both = Both::new(&[("a.md", "one")]);
    both.take("a.md");
    later();
    std::fs::write(both.here("a.md"), "mine").unwrap();
    std::fs::write(both.here("new.md"), "").unwrap();
    std::fs::write(both.here(".gitignore"), "target\n").unwrap();
    std::fs::write(both.here("a.northroom-writing"), "half").unwrap();
    std::fs::create_dir_all(both.here("Dropped/in")).unwrap();
    std::fs::write(both.here("Dropped/in/x.txt"), vec![b'x'; 2_500_000]).unwrap();
    both.settle();
    let read = |name: &str| std::fs::read(both.there.join(name)).unwrap();
    assert_eq!(read("a.md"), b"mine");
    assert_eq!(read("new.md"), b"");
    assert_eq!(read(".gitignore"), b"target\n");
    assert_eq!(read("Dropped/in/x.txt"), vec![b'x'; 2_500_000]);
    assert!(!both.there.join("a.northroom-writing").exists());
    // Known to be the same on both sides now: nothing more is said.
    both.asked.clear();
    both.settle();
    assert_eq!(both.asked, Vec::new());
}

#[test]
fn a_folder_dropped_here_goes_there_whole_though_the_link_goes_and_the_app_quits_halfway() {
    let mut both = Both::new(&[]);
    for name in ["a", "b", "c", "d"] {
        let folder = both.here("Dropped").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("x.bin"), vec![b'x'; 12_000_000]).unwrap();
    }
    // The folder is made there, and those in it, and two files are on their way.
    both.state.look_again();
    for _ in 0..2 {
        for ask in std::mem::take(&mut both.state.asks) {
            both.do_there(ask);
        }
    }
    let going = |both: &Both| (both.state.going.len(), both.state.to_go.len());
    assert_eq!(going(&both), (2, 2), "no more than there is room for");
    both.state.link_went();
    both.state.keep();
    let keeps_in = both.state.places.keeps_in.clone();
    both.state = State::open(keeps_in, "Laptop".to_owned());
    both.connect();
    for name in ["a", "b", "c", "d"] {
        let path = both.there.join("Dropped").join(name).join("x.bin");
        assert_eq!(std::fs::read(path).unwrap().len(), 12_000_000);
    }
    assert!(both.state.ledger.made.is_empty());
}

#[test]
fn a_file_changed_on_both_sides_is_both() {
    let mut both = Both::new(&[("a.md", "one")]);
    both.take("a.md");
    later();
    std::fs::write(both.there.join("a.md"), "theirs").unwrap();
    std::fs::write(both.here("a.md"), "mine, longer").unwrap();
    both.settle();
    for side in [both.there.clone(), both.here("")] {
        let read = |name: &str| std::fs::read_to_string(side.join(name)).unwrap();
        assert_eq!(read("a.md"), "theirs");
        assert_eq!(read("a (Laptop).md"), "mine, longer");
    }
}

#[test]
fn a_file_written_there_just_before_one_from_here_arrives_is_not_written_over() {
    let mut both = Both::new(&[("a.md", "one")]);
    both.take("a.md");
    later();
    std::fs::write(both.here("a.md"), "mine").unwrap();
    // Not known here yet: the folder was listed before.
    std::fs::write(both.there.join("a.md"), "theirs").unwrap();
    both.state.look_again();
    both.answer();
    both.settle();
    let read = |name: &str| std::fs::read_to_string(both.there.join(name)).unwrap();
    assert_eq!(
        (read("a.md"), read("a (Laptop).md")),
        ("theirs".to_owned(), "mine".to_owned())
    );
}

#[test]
fn a_move_and_a_delete_are_made_there_by_name_and_put_right_when_refused() {
    let mut both = Both::new(&[("a.md", "one"), ("Old/c.md", "c"), ("taken.md", "t")]);
    both.view(&["Old"], &[]);
    both.take("Old/c.md");
    both.moves("Old", "New");
    let landed = both.trashes("a.md");
    both.settle();
    both.view(&["New"], &[]);
    assert_eq!(both.names(""), ["New/", "[taken.md]"]);
    assert_eq!(both.names("New"), ["c.md"], "still the copy there was");
    assert!(both.there.join("New/c.md").exists() && !both.there.join("Old").exists());
    assert!(!both.there.join("a.md").exists());
    // Undone, it is back on both sides, and is the file it was.
    std::fs::rename(&landed, both.here("a.md")).unwrap();
    let back = both.here("a.md");
    both.state.moved_here(&landed, &back);
    both.settle();
    assert_eq!(both.names(""), ["New/", "[a.md]", "[taken.md]"]);
    assert_eq!(both.take("a.md"), "one");
    both.trashes("a.md");
    both.settle();

    // There by that name since: it is not replaced, and what was moved here is where it was.
    std::fs::write(both.there.join("since.md"), "s").unwrap();
    both.moves("taken.md", "since.md");
    both.settle();
    assert_eq!(both.names(""), ["New/", "[since.md]", "[taken.md]"]);
    assert_eq!(both.take("since.md"), "s");
}

#[test]
fn what_was_done_here_while_the_link_was_down_is_done_there_when_it_is_back_once() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b"), ("c.md", "c")]);
    both.take("a.md");
    // One change is on its way as the link goes, and was made there.
    both.trashes("c.md");
    let token = both.state.ledger.arranging[0].token.clone();
    std::fs::remove_file(both.there.join("c.md")).unwrap();
    both.state.link_went();
    both.asked.clear();
    later();
    std::fs::write(both.here("a.md"), "on the train").unwrap();
    both.moves("b.md", "d.md");
    both.state.look_again();
    assert!(both.state.asks.is_empty());
    both.connect();
    assert_eq!(both.names(""), ["[d.md]", "a.md"]);
    assert_eq!(
        std::fs::read(both.there.join("a.md")).unwrap(),
        b"on the train"
    );
    let mut asked = both.asked.iter();
    assert!(
        asked.any(|ask| matches!(ask, Ask::Arrange { token: again, .. } if *again == token)),
        "said again by the name it had, so it is not done twice"
    );
}

#[test]
fn a_long_file_that_changes_is_copied_again_only_while_it_is_open() {
    let mut both = Both::new(&[("log.txt", "")]);
    std::fs::write(both.there.join("log.txt"), vec![b'a'; 3_000_000]).unwrap();
    both.settle();
    both.view(&[], &["log.txt"]);
    both.take("log.txt");
    let grow = |both: &Both| {
        later();
        let path = both.there.join("log.txt");
        let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(b"more").unwrap();
    };
    grow(&both);
    std::thread::sleep(RESTS_FOR);
    both.settle();
    assert_eq!(
        std::fs::read(both.here("log.txt")).unwrap().len(),
        3_000_004
    );
    both.view(&[], &[]);
    grow(&both);
    std::thread::sleep(RESTS_FOR);
    both.settle();
    assert_eq!(both.names(""), ["[log.txt]"]);
    assert_eq!(both.take("log.txt").len(), 3_000_008);
}

#[test]
fn a_file_is_named_there_as_the_system_resolves_it_or_as_people_do() {
    let places = |at: &str| Places {
        keeps_in: PathBuf::from("/kept"),
        at: Some(at.to_owned()),
    };
    let plan = Some(PathBuf::from("/kept").join(DRIVE).join("Plan.md"));
    let windows = places("//?/C:/Users/me/Work");
    assert_eq!(windows.here("//?/C:/Users/me/Work/Plan.md"), plan);
    assert_eq!(windows.here("C:/Users/me/Work/Plan.md"), plan);
    assert_eq!(windows.here("C:/Users/me/Workshop/Plan.md"), None);
    assert_eq!(
        places("/Users/me/Work").here("/Users/me/Work/Plan.md"),
        plan
    );
}

// A path outside the drive on Windows holds a `:`, which no name kept there may.
#[cfg(unix)]
#[test]
fn a_file_from_outside_the_drive_is_kept_apart_and_looked_at_again_on_each_link() {
    let mut both = Both::new(&[]);
    let outside = tempfile::tempdir().unwrap();
    let shot = outside.path().canonicalize().unwrap().join("shot.png");
    std::fs::write(&shot, "one").unwrap();
    let there = shot.to_str().unwrap().to_owned();
    both.state.want(&there);
    both.settle();
    let here = both.state.places.here(&there).unwrap();
    assert!(here.starts_with(both.state.places.keeps_in.join(OUTSIDE)));
    assert_eq!(both.state.places.there(&here).as_deref(), Some(&*there));
    assert_eq!(std::fs::read(&here).unwrap(), b"one");
    later();
    std::fs::write(&shot, "two").unwrap();
    both.state.link_went();
    both.connect();
    both.state.want(&there);
    both.settle();
    assert_eq!(std::fs::read(&here).unwrap(), b"two");
}

#[test]
fn a_name_that_leads_elsewhere_is_no_place_here_and_a_database_in_use_is_not_written() {
    let mut both = Both::new(&[("shop.db", "rows"), ("shop.db-wal", "log")]);
    for path in ["/a/../../b", "relative", "/a/./b"] {
        assert_eq!(both.state.places.here(path), None, "{path}");
    }
    assert_eq!(both.state.places.there(Path::new("/etc/hosts")), None);
    both.take("shop.db");
    later();
    std::fs::write(both.here("shop.db"), "changed").unwrap();
    both.settle();
    assert_eq!(std::fs::read(both.there.join("shop.db")).unwrap(), b"rows");
    assert_eq!(both.state.names_not_sent(), ["shop.db"]);
}

#[test]
fn another_folder_there_takes_the_place_of_the_one_before_and_nothing_unsent_is_lost() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b")]);
    both.take("a.md");
    both.take("b.md");
    both.state.link_went();
    later();
    std::fs::write(both.here("b.md"), "unsent").unwrap();
    let other = tempfile::tempdir().unwrap();
    both.there = other.path().canonicalize().unwrap();
    std::fs::write(both.there.join("c.md"), "c").unwrap();
    both.state.keep();
    both.connect();
    assert_eq!(both.names(""), ["[c.md]"]);
    let [left] = &both.state.left_over[..] else {
        panic!("one folder is left over: {:?}", both.state.left_over);
    };
    assert_eq!(std::fs::read(left.join("b.md")).unwrap(), b"unsent");
    assert!(!both.there.join("b.md").exists());
}

#[test]
fn a_file_named_from_a_folder_not_in_view_is_found_and_its_folders_are_not_made_there_again() {
    let mut both = Both::new(&[("a/b/c.md", "deep"), ("notes.md", "top")]);
    let path = both.path("a/b/c.md");
    both.state.look_for(path.clone());
    both.settle();
    assert_eq!(both.names("a/b"), ["[c.md]"]);
    assert_eq!(both.take("a/b/c.md"), "deep");
    let made = |ask: &Ask| matches!(ask, Ask::Arrange { .. } | Ask::Write { .. });
    assert!(!both.asked.iter().any(made), "{:?}", both.asked);

    // So is one that is read before anything said it is there.
    std::fs::create_dir_all(both.there.join("x/y")).unwrap();
    std::fs::write(both.there.join("x/y/z.md"), "z").unwrap();
    assert_eq!(both.take("x/y/z.md"), "z");
    both.view(&["x", "x/y"], &[]);
    assert_eq!(both.names("x/y"), ["z.md"]);
    assert!(!both.asked.iter().any(made), "{:?}", both.asked);
}

#[test]
fn what_was_made_there_after_its_folder_was_listed_is_not_taken_for_gone() {
    let mut both = Both::new(&[("notes.md", "top")]);
    both.view(&[], &[]);
    for name in ["x/named.md", "x/read.md", "beside.md"] {
        let there = both.there.join(name);
        std::fs::create_dir_all(there.parent().unwrap()).unwrap();
        std::fs::write(there, "new").unwrap();
    }
    // An agent names one, and shows two, before the drive is listed again.
    both.state.look_for(both.path("x/named.md"));
    both.state.want(&both.path("x/read.md"));
    both.state.want(&both.path("beside.md"));
    both.answer();
    both.state.look_again();
    both.answer();
    assert_eq!(both.names("x"), ["[named.md]", "read.md"]);
    assert_eq!(both.names(""), ["[notes.md]", "beside.md", "x/"]);

    // One that is still on no list later has gone since.
    std::fs::remove_file(both.there.join("beside.md")).unwrap();
    both.state.learned.clear();
    both.settle();
    assert_eq!(both.names(""), ["[notes.md]", "x/"]);
}

#[test]
fn a_file_that_is_not_there_is_asked_for_once_in_a_while() {
    let mut both = Both::new(&[("notes.md", "top")]);
    let path = both.path("gone.md");
    let finds = |both: &Both| {
        let find = |ask: &&Ask| matches!(ask, Ask::Find { .. });
        both.asked.iter().filter(find).count()
    };
    for _ in 0..3 {
        both.state.look_for(path.clone());
        both.settle();
    }
    assert_eq!(
        (finds(&both), both.names("")),
        (1, vec!["[notes.md]".to_owned()])
    );
    // On another link it may be there by now.
    both.state.link_went();
    both.connect();
    both.state.look_for(path);
    both.settle();
    assert_eq!(finds(&both), 2);
}

#[test]
fn a_folder_a_conversation_names_files_in_is_kept_as_it_is_there() {
    let mut both = Both::new(&[("work/a.md", "a"), ("other/b.md", "b")]);
    let work = both.here("work");
    both.state.look_in(&work);
    both.settle();
    assert_eq!(both.names("work"), ["[a.md]"]);
    // It stays so as the window shows other folders, and what is saved in it goes there.
    both.view(&["other"], &[]);
    std::fs::write(both.here("work/New.csv"), "1,2").unwrap();
    both.settle();
    let saved = std::fs::read_to_string(both.there.join("work/New.csv"));
    assert_eq!(saved.unwrap(), "1,2");
}

#[test]
fn a_copy_and_an_archive_are_made_by_the_computer_whose_files_they_are() {
    let mut both = Both::new(&[
        ("Film.mov", "the film"),
        ("site/index.html", "<p>"),
        ("site/deep/a.txt", "a"),
    ]);
    // Neither was copied here, and "deep" was never looked into.
    let (from, to) = (both.here("Film.mov"), both.here("Film 2.mov"));
    place_stand_in(&from, &to).unwrap();
    assert!(place_stand_in(&from, &to).is_err(), "taken");
    both.state.copied_here(&from, &to);
    let (from, to) = (both.here("site"), both.here("site 2"));
    place_stand_in(&from, &to).unwrap();
    both.state.copied_here(&from, &to);
    assert_eq!(
        both.names(""),
        ["[Film 2.mov]", "[Film.mov]", "site 2/", "site/"]
    );
    both.settle();
    let there = |name: &str| std::fs::read_to_string(both.there.join(name)).unwrap();
    assert_eq!(there("Film 2.mov"), "the film");
    assert_eq!(there("site 2/deep/a.txt"), "a");
    let asked = |ask: &Ask| matches!(ask, Ask::Read { .. } | Ask::Write { .. });
    assert!(!both.asked.iter().any(asked), "no bytes crossed the link");
    both.view(&["site 2"], &[]);
    assert_eq!(both.names("site 2"), ["[index.html]", "deep/"]);
    assert_eq!(both.take("Film 2.mov"), "the film");

    both.asked.clear();
    let files = ["Film.mov", "site"].map(|name| both.here(name));
    both.state.compress(&files);
    both.settle();
    let paths = ["Film.mov", "site"].map(|name| both.path(name)).to_vec();
    let asked = both.asked.iter().find_map(|ask| match ask {
        Ask::Arrange { change, .. } => Some(change.clone()),
        _ => None,
    });
    assert_eq!(asked, Some(Arrange::Compress { paths }));
}

#[test]
fn a_copy_that_computer_refuses_does_not_stay_here() {
    let mut both = Both::new(&[("Film.mov", "the film")]);
    let (from, to) = (both.here("Film.mov"), both.here("Film 2.mov"));
    place_stand_in(&from, &to).unwrap();
    std::fs::remove_file(both.there.join("Film.mov")).unwrap();
    both.state.copied_here(&from, &to);
    both.settle();
    assert_eq!(both.names(""), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_stand_in_can_never_be_read_not_even_as_it_is_made() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Film.mov");
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let reads = scope.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if let Ok(bytes) = std::fs::read(&path) {
                    return Some(bytes.len());
                }
            }
            None
        });
        for _ in 0..2_000 {
            stand_in(
                &path,
                Stamp {
                    size: 64,
                    changed: 1_000,
                },
            )
            .unwrap();
            std::fs::remove_file(&path).unwrap();
        }
        over.store(true, Ordering::Relaxed);
        assert_eq!(
            reads.join().unwrap(),
            None,
            "it was read as a file of its own"
        );
    });
}

/// What is `here` by its name in the drive, as words.
fn words(both: &Both, name: &str) -> String {
    std::fs::read_to_string(both.here(name)).unwrap()
}

fn words_there(both: &Both, name: &str) -> String {
    std::fs::read_to_string(both.there.join(name)).unwrap()
}

/// The app quits, and starts again with the link still down.
fn restart(both: &mut Both) {
    both.state.link_went();
    both.state.keep();
    let keeps_in = both.state.places.keeps_in.clone();
    both.state = State::open(keeps_in, "Laptop".to_owned());
}

#[test]
fn a_file_that_cannot_be_set_aside_keeps_its_name_and_is_not_written_over() {
    // As long as a name may be: with this computer's name after it, it is shortened.
    let long = format!("{}.md", "n".repeat(252));
    let mut both = Both::new(&[(&long, "one"), ("sub/b.md", "one")]);
    both.take(&long);
    later();
    std::fs::write(both.there.join(&long), "theirs").unwrap();
    std::fs::write(both.here(&long), "mine, longer").unwrap();
    both.settle();
    assert_eq!(words(&both, &long), "theirs");
    let names = both.names("");
    let aside = names.iter().find(|name| name.ends_with("(Laptop).md"));
    assert_eq!(words_there(&both, aside.unwrap()), "mine, longer");

    #[cfg(unix)]
    {
        // Nothing can be renamed in a folder that is not to be changed.
        both.view(&["sub"], &[]);
        both.take("sub/b.md");
        later();
        std::fs::write(both.there.join("sub/b.md"), "theirs").unwrap();
        std::fs::write(both.here("sub/b.md"), "mine, longer").unwrap();
        allow(&both.here("sub"), 0o500).unwrap();
        both.settle();
        allow(&both.here("sub"), 0o700).unwrap();
        assert_eq!(words(&both, "sub/b.md"), "mine, longer");
        assert_eq!(words_there(&both, "sub/b.md"), "theirs");
        assert_eq!(both.state.names_not_sent(), ["b.md"]);
    }
}

#[test]
fn a_computer_that_is_forgotten_leaves_what_never_got_there() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b"), ("sub/c.md", "c")]);
    both.take("a.md");
    both.take("b.md");
    both.state.link_went();
    later();
    std::fs::write(both.here("a.md"), "on the train").unwrap();
    std::fs::write(both.here("new.md"), "made on the train").unwrap();
    std::fs::write(both.here("thrown.md"), "and thrown away").unwrap();
    both.trashes("thrown.md");
    both.state.forget();
    let left = std::mem::take(&mut both.state.left_over);
    let there = both.there.file_name().unwrap();
    let unsent = both.state.places.keeps_in.join(UNSENT);
    assert_eq!(left, [unsent.join(there), unsent.join("thrown.md")]);
    assert_eq!(names_in(&left[0]), names(&["a.md", "new.md"]));
    assert!(!both.state.places.drive().exists());
    // Not put in the trash yet as the app quit: it is once it starts again.
    let state = State::open(both.state.places.keeps_in.clone(), "Laptop".to_owned());
    assert_eq!(state.left_over.len(), 2);
}

fn names(names: &[&str]) -> HashSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_file_written_all_the_while_it_is_read_is_never_taken_for_the_one_there() {
    let whole = |letter: &str| letter.repeat(PIECE_BYTES + 10);
    let mut both = Both::new(&[("log.txt", &whole("a"))]);
    let path = both.path("log.txt");
    both.state.want(&path);
    // It changes between its two pieces, each time.
    for letter in ["b", "c", "d", "e", "f", "g"] {
        for ask in std::mem::take(&mut both.state.asks) {
            both.do_there(ask);
        }
        later();
        std::fs::write(both.there.join("log.txt"), whole(letter)).unwrap();
    }
    let known = both.state.ledger.files.get(&path).copied();
    let now = Stamp::of(&both.there.join("log.txt")).unwrap();
    assert!(known.is_some_and(|known| known.there != now), "{known:?}");
    // What is saved here on top of the mix is not written over the one there.
    later();
    std::fs::write(both.here("log.txt"), "mine").unwrap();
    both.settle();
    assert_eq!(words_there(&both, "log.txt"), whole("g"));
    assert_eq!(words_there(&both, "log (Laptop).txt"), "mine");
}

#[test]
fn two_names_there_that_are_one_here_are_one_file_and_change_nothing() {
    let mut both = Both::new(&[("a.md", "one")]);
    if !both.here("A.md").exists() {
        // Names that differ in their capitals only are two here.
        return;
    }
    both.take("a.md");
    let (first, second) = (both.path("A.md"), both.path("a.md"));
    let stamp = Stamp::of(&meant(&second)).unwrap();
    let one = |name: &str, size| Listed {
        name: name.to_owned(),
        folder: false,
        stamp: Stamp { size, ..stamp },
    };
    // As another system lists them, which can hold both.
    let holds = [one("A.md", 7), one("a.md", stamp.size)];
    let data = packed(&serde_json::to_vec(&holds).unwrap());
    let at = said(&both.there);
    both.state.listing(String::new(), &at, &data);
    both.state.look_again();
    assert_eq!(
        (both.names(""), both.state.asks.len()),
        (vec!["a.md".to_owned()], 0)
    );
    // The other can't be opened here: it would take the place of the first.
    both.state.want(&first);
    assert!(both.state.could_not_read(&first) && both.state.asks.is_empty());
    assert_eq!(words(&both, "a.md"), "one");
}

#[test]
fn what_never_was_there_is_moved_and_deleted_here_only() {
    let mut both = Both::new(&[]);
    both.state.link_went();
    std::fs::write(both.here("Untitled.md"), "mine").unwrap();
    std::fs::write(both.here("Scratch.md"), "scratch").unwrap();
    std::fs::create_dir(both.here("New Folder")).unwrap();
    both.moves("Untitled.md", "Plan.md");
    both.trashes("Scratch.md");
    both.moves("New Folder", "Trip");
    // Files and a folder with those names were made there meanwhile.
    std::fs::write(both.there.join("Untitled.md"), "theirs").unwrap();
    std::fs::write(both.there.join("Scratch.md"), "theirs").unwrap();
    std::fs::create_dir(both.there.join("New Folder")).unwrap();
    both.connect();
    assert_eq!(words_there(&both, "Untitled.md"), "theirs");
    assert_eq!(words_there(&both, "Scratch.md"), "theirs");
    assert_eq!(words_there(&both, "Plan.md"), "mine");
    let all = [
        "New Folder/",
        "Plan.md",
        "Trip/",
        "[Scratch.md]",
        "[Untitled.md]",
    ];
    assert_eq!(both.names(""), all);
    assert!(both.there.join("Trip").is_dir() && both.there.join("New Folder").is_dir());
}

#[test]
fn a_file_deleted_here_long_ago_is_not_the_one_there_now() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b")]);
    both.take("a.md");
    both.state.link_went();
    both.trashes("a.md");
    both.trashes("b.md");
    later();
    std::fs::write(both.there.join("a.md"), "written since").unwrap();
    both.connect();
    assert_eq!(words_there(&both, "a.md"), "written since");
    assert!(!both.there.join("b.md").exists());
    assert_eq!(both.names(""), ["[a.md]"]);
}

#[test]
fn what_was_moved_and_deleted_with_no_link_outlasts_the_app() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b"), ("c.md", "c")]);
    both.take("a.md");
    both.state.link_went();
    both.moves("a.md", "d.md");
    both.trashes("b.md");
    std::fs::write(both.here("mine.md"), "only here").unwrap();
    both.trashes("mine.md");
    // Done, undone and done again is done.
    both.moves("c.md", "e.md");
    both.moves("e.md", "c.md");
    both.moves("c.md", "e.md");
    restart(&mut both);
    let left = std::mem::take(&mut both.state.left_over);
    assert_eq!(std::fs::read(&left[0]).unwrap(), b"only here");
    both.connect();
    assert_eq!(both.names(""), ["[e.md]", "d.md"]);
    assert_eq!(listed_names(&both), names(&["d.md", "e.md"]));
}

fn listed_names(both: &Both) -> HashSet<String> {
    names_in(&both.there)
}

#[test]
fn a_file_whose_answer_was_lost_is_not_sent_again_as_another() {
    let mut both = Both::new(&[("a.md", "one")]);
    both.take("a.md");
    later();
    std::fs::write(both.here("a.md"), "mine").unwrap();
    std::fs::write(both.here("new.md"), "new").unwrap();
    both.state.look_again();
    // Both are written there, and the link goes with the answers.
    let asks = std::mem::take(&mut both.state.asks);
    let heard = std::mem::take(&mut both.state.going);
    for ask in asks {
        both.do_there(ask);
    }
    assert_eq!(heard.len(), 2);
    both.state.link_went();
    both.connect();
    assert_eq!(both.names(""), ["a.md", "new.md"]);
    assert_eq!(words_there(&both, "a.md"), "mine");
}

#[test]
fn a_file_renamed_or_deleted_while_it_is_on_its_way_there_is_still_one() {
    let mut both = Both::new(&[("a.md", "one"), ("b.md", "b")]);
    both.take("a.md");
    both.take("b.md");
    later();
    std::fs::write(both.here("a.md"), "mine").unwrap();
    std::fs::write(both.here("b.md"), "mine too").unwrap();
    both.state.look_again();
    assert_eq!(both.state.going.len(), 2);
    both.moves("a.md", "c.md");
    let landed = both.trashes("b.md");
    let arranged = |ask: &Ask| matches!(ask, Ask::Arrange { .. });
    assert!(
        !both.state.asks.iter().any(arranged),
        "not before the files are there"
    );
    both.settle();
    assert_eq!(both.names(""), ["c.md"]);
    assert_eq!(words_there(&both, "c.md"), "mine");
    // Put back, it is the file it was, and is not taken for another.
    std::fs::rename(&landed, both.here("b.md")).unwrap();
    let back = both.here("b.md");
    both.state.moved_here(&landed, &back);
    both.settle();
    assert_eq!(both.names(""), ["b.md", "c.md"]);
    assert_eq!(words_there(&both, "b.md"), "mine too");
}

#[test]
fn what_is_put_in_a_folder_made_with_no_link_gets_there() {
    let mut both = Both::new(&[("x.md", "x"), ("y.md", "y")]);
    both.take("x.md");
    both.state.link_went();
    std::fs::create_dir_all(both.here("New/Deep")).unwrap();
    both.moves("x.md", "New/Deep/x.md");
    let (from, to) = (both.here("y.md"), both.here("New/y.md"));
    place_stand_in(&from, &to).unwrap();
    both.state.copied_here(&from, &to);
    both.connect();
    assert_eq!(words_there(&both, "New/Deep/x.md"), "x");
    assert_eq!(words_there(&both, "New/y.md"), "y");
    assert_eq!(both.names(""), ["New/", "[y.md]"]);
}

#[test]
fn a_copy_of_what_is_only_here_is_made_here() {
    let mut both = Both::new(&[("a.md", "one")]);
    both.take("a.md");
    both.state.link_went();
    later();
    std::fs::write(both.here("a.md"), "changed on the train").unwrap();
    let (from, to) = (both.here("a.md"), both.here("a 2.md"));
    place_stand_in(&from, &to).unwrap();
    both.state.copied_here(&from, &to);
    assert_eq!(words(&both, "a 2.md"), "changed on the train");
    both.connect();
    assert_eq!(words_there(&both, "a 2.md"), "changed on the train");
}

#[test]
fn a_folder_that_computer_does_not_make_is_asked_for_once_on_a_link() {
    let mut both = Both::new(&[]);
    // A file has its name there, which no listing says.
    let path = both.path("Mine");
    std::fs::create_dir(both.here("Mine")).unwrap();
    both.state.look_again();
    let asked = both.state.asks.pop();
    let Some(Ask::Arrange { token, change }) = asked else {
        panic!("it is asked for: {asked:?}");
    };
    assert_eq!(change, Arrange::MakeFolder { path });
    both.arranged += 1;
    both.state.answered(&token, false);
    both.settle();
    both.settle();
    assert!(!both.there.join("Mine").exists() && both.here("Mine").is_dir());
    assert_eq!(both.state.names_not_sent(), ["Mine"]);
    both.state.link_went();
    both.connect();
    assert!(
        both.there.join("Mine").is_dir(),
        "asked for again on the next"
    );
}

#[test]
fn what_was_made_with_no_link_gets_there_from_a_folder_no_longer_in_view() {
    let mut both = Both::new(&[("sub/a.md", "a")]);
    both.view(&["sub"], &[]);
    both.state.link_went();
    std::fs::write(both.here("sub/new.md"), "made on the train").unwrap();
    both.state.look_again();
    both.state.view(&[], &[]);
    restart(&mut both);
    both.connect();
    assert_eq!(words_there(&both, "sub/new.md"), "made on the train");
}

/// Duplicates what is at `from` here, as the app does.
fn duplicates(both: &mut Both, from: &str, to: &str) {
    let (from, to) = (both.here(from), both.here(to));
    place_stand_in(&from, &to).unwrap();
    both.state.copied_here(&from, &to);
}

#[test]
fn a_file_moved_into_a_folder_made_here_stays_until_that_computer_moved_it() {
    let mut both = Both::new(&[("x.md", "x"), ("gone.md", "words")]);
    both.take("x.md");
    both.take("gone.md");
    both.state.link_went();
    std::fs::create_dir(both.here("New")).unwrap();
    both.moves("x.md", "New/x.md");
    both.moves("gone.md", "New/gone.md");
    // Its move will be refused: the copy here is all there is.
    std::fs::remove_file(both.there.join("gone.md")).unwrap();
    both.state.link_came();
    let asks = std::mem::take(&mut both.state.asks);
    let (made, rest): (Vec<_>, Vec<_>) = asks.into_iter().partition(|ask| {
        let change = match ask {
            Ask::Arrange { change, .. } => change,
            _ => return false,
        };
        matches!(change, Arrange::MakeFolder { .. })
    });
    for ask in made {
        both.do_there(ask);
    }
    assert_eq!(both.names("New"), ["gone.md", "x.md"]);
    for ask in rest {
        both.do_there(ask);
    }
    both.settle();
    assert_eq!(both.names("New"), ["gone.md", "x.md"]);
    assert_eq!(words(&both, "New/gone.md"), "words");
    both.view(&["New"], &[]);
    assert_eq!(words_there(&both, "New/x.md"), "x");
    assert_eq!(words_there(&both, "New/gone.md"), "words");
}

#[test]
fn a_copy_of_a_folder_has_what_was_not_sent_of_it_yet() {
    let mut both = Both::new(&[("F/a.md", "old"), ("F/b.md", "b"), ("F/deep/c.md", "c")]);
    both.view(&["F"], &[]);
    both.take("F/a.md");
    both.state.link_went();
    later();
    std::fs::write(both.here("F/a.md"), "new words").unwrap();
    std::fs::write(both.here("F/new.md"), "made").unwrap();
    std::fs::create_dir(both.here("F/Mine")).unwrap();
    std::fs::write(both.here("F/Mine/d.md"), "d").unwrap();
    both.state.look_again();
    duplicates(&mut both, "F", "F 2");
    restart(&mut both);
    both.connect();
    for folder in ["F", "F 2"] {
        let read = |name: &str| words_there(&both, &format!("{folder}/{name}"));
        assert_eq!(read("a.md"), "new words", "{folder}");
        assert_eq!(read("new.md"), "made", "{folder}");
        assert_eq!(read("b.md"), "b", "{folder}");
        assert_eq!(read("deep/c.md"), "c", "{folder}");
        let holds = names_in(&both.there.join(folder));
        assert_eq!(holds, names(&["Mine", "a.md", "b.md", "deep", "new.md"]));
    }
    assert_eq!(words_there(&both, "F 2/Mine/d.md"), "d");
}

#[test]
fn a_copy_of_a_folder_writes_over_nothing_that_has_its_name_there() {
    let mut both = Both::new(&[("F/a.md", "old")]);
    both.view(&["F"], &[]);
    both.take("F/a.md");
    both.state.link_went();
    later();
    std::fs::write(both.here("F/a.md"), "new words").unwrap();
    duplicates(&mut both, "F", "F 2");
    std::fs::create_dir(both.there.join("F 2")).unwrap();
    std::fs::write(both.there.join("F 2/a.md"), "theirs").unwrap();
    both.connect();
    assert_eq!(words_there(&both, "F 2/a.md"), "theirs");
    assert_eq!(words_there(&both, "F 2/a (Laptop).md"), "new words");
}

#[test]
fn a_database_opened_there_while_the_link_was_down_is_not_written() {
    let mut both = Both::new(&[("shop.db", "rows")]);
    both.take("shop.db");
    both.state.link_went();
    later();
    std::fs::write(both.here("shop.db"), "changed").unwrap();
    std::fs::write(both.there.join("shop.db-wal"), "log").unwrap();
    both.connect();
    assert_eq!(words_there(&both, "shop.db"), "rows");
    assert_eq!(words(&both, "shop.db"), "changed");
    assert_eq!(both.state.names_not_sent(), ["shop.db"]);
}

#[test]
fn a_file_that_is_a_folder_there_now_is_one_here() {
    let mut both = Both::new(&[("away", "never opened"), ("copied", "opened")]);
    both.take("copied");
    for name in ["away", "copied"] {
        std::fs::remove_file(both.there.join(name)).unwrap();
        std::fs::create_dir(both.there.join(name)).unwrap();
    }
    both.settle();
    assert_eq!(both.names(""), ["away/", "copied/"]);
}

#[cfg(unix)]
#[test]
fn a_file_gone_there_that_cannot_be_removed_here_is_not_sent_back() {
    let mut both = Both::new(&[("sub/a.md", "a"), ("sub/b.md", "b"), ("sub/in/c.md", "c")]);
    both.view(&["sub", "sub/in"], &[]);
    both.take("sub/a.md");
    both.take("sub/in/c.md");
    allow(&both.here("sub/in"), 0o500).unwrap();
    allow(&both.here("sub"), 0o500).unwrap();
    std::fs::remove_file(both.there.join("sub/a.md")).unwrap();
    std::fs::remove_dir_all(both.there.join("sub/in")).unwrap();
    both.settle();
    both.settle();
    allow(&both.here("sub"), 0o700).unwrap();
    allow(&both.here("sub/in"), 0o700).unwrap();
    assert_eq!(names_in(&both.there.join("sub")), names(&["b.md"]));
    both.settle();
    assert_eq!(both.names("sub"), ["[b.md]"]);
}

#[test]
fn what_a_list_too_long_leaves_out_is_not_taken_for_gone() {
    let mut both = Both::new(&[("a.md", "one")]);
    both.take("a.md");
    std::fs::write(both.here("new.md"), "new").unwrap();
    // As long as one may be, of names that have no place here.
    let one = Listed {
        name: "a/b".to_owned(),
        folder: false,
        stamp: Stamp::default(),
    };
    let data = packed(&serde_json::to_vec(&vec![one; LISTED_MOST]).unwrap());
    let at = said(&both.there);
    both.state.listing(String::new(), &at, &data);
    both.state.look_again();
    assert_eq!(both.names(""), ["a.md", "new.md"]);
    both.answer();
    assert_eq!(words_there(&both, "new.md"), "new");
    later();
    std::fs::write(both.here("a.md"), "mine").unwrap();
    both.state.all_listed(both.arranged);
    both.answer();
    assert_eq!(words_there(&both, "a.md"), "mine");
}

#[test]
fn a_file_too_large_to_be_copied_is_not_asked_for_again() {
    let mut both = Both::new(&[("Film.mov", "film")]);
    let path = both.path("Film.mov");
    both.state.want(&path);
    both.state.asks.clear();
    let now = Stamp {
        size: TAKEN_MOST_BYTES + 1,
        changed: 1,
    };
    let data = crate::remote::bytes::written(b"film");
    both.state.bytes(&path, 0, now, &data);
    both.state.want(&path);
    assert!(both.state.could_not_read(&path) && both.state.asks.is_empty());
}

#[test]
fn a_stand_in_put_in_the_place_of_a_file_is_one() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("log.txt");
    std::fs::write(&path, "copied").unwrap();
    let stamp = Stamp {
        size: 9,
        changed: 1_000,
    };
    stand_in(&path, stamp).unwrap();
    assert!(is_stand_in(&std::fs::metadata(&path).unwrap()));
}

#[test]
fn a_name_windows_cannot_have_is_no_place_there() {
    let not_held = ["notes 10:30.md", "a:b.md", "What now?.md", "aux.md", "end."];
    for name in not_held {
        assert!(!is_held_by_windows(name), "{name}");
        assert_eq!(plain(name), cfg!(not(windows)), "{name}");
    }
    for name in ["notes.md", ".gitignore", "Über uns (2).txt"] {
        assert!(is_held_by_windows(name) && plain(name), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn what_is_kept_of_a_computer_is_the_person_s_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let folder = tempfile::tempdir().unwrap();
    let keeps_in = folder.path().join("elsewhere/desk");
    // Also one made before by anything else.
    std::fs::create_dir_all(&keeps_in).unwrap();
    allow(&keeps_in, 0o755).unwrap();
    State::open(keeps_in.clone(), "Laptop".to_owned());
    assert_eq!(mode(&keeps_in), 0o700);
    let (part, to) = (keeps_in.join("coming/1"), keeps_in.join("drive/.env"));
    add(&part, 0, b"KEY=1").unwrap();
    assert_eq!(mode(&part), 0o600);
    fill(&part, &to, Stamp::default()).unwrap();
    assert_eq!(mode(&to), 0o600);
}

/// Windows keeps nobody from writing to a stand-in, and leaves it its mark.
#[cfg(windows)]
#[test]
fn what_a_program_writes_over_a_stand_in_is_not_lost() {
    let mut both = Both::new(&[("a.md", "theirs")]);
    std::fs::write(both.here("a.md"), "mine, longer").unwrap();
    assert!(!is_stand_in(&std::fs::metadata(both.here("a.md")).unwrap()));
    both.settle();
    assert_eq!(words_there(&both, "a.md"), "theirs");
    assert_eq!(words_there(&both, "a (Laptop).md"), "mine, longer");
}
