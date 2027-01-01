//! The folders another computer has in view (ADR-0032). It shows this computer's drive in a
//! window of its own, and is told what each folder it has open holds: at once, and again
//! whenever that changes, from what the system says of the folder (`drive::watch`). `Views` is
//! the end that has the folders; what the other end makes of them is `reach::drive`.

use crate::drive::watch::FolderWatch;
use crate::remote::protocol::Stamp;
use crate::Relock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LockResult, Mutex, MutexGuard, PoisonError, WaitTimeoutResult};
use std::time::Duration;

/// How long after a change the folders are listed, so many files written together are one
/// listing.
const SETTLES_IN: Duration = Duration::from_millis(20);
/// The least time between two rounds of listing, for a file that is written all the while.
const LISTS_EVERY: Duration = Duration::from_millis(150);
/// How often folders the system would not watch are listed.
pub(crate) const UNWATCHED_EVERY: Duration = Duration::from_secs(3);
/// The most of a folder that is listed, the first by name: one message to a device carries no
/// more. A list this long may not be of all that is there.
pub(crate) const LISTED_MOST: usize = 50_000;
/// How the files end that hold what is being written until it is whole
/// (`run::waiting_path`, `drive::replace`).
const WAITING: [&str; 2] = [".nrwrite", crate::drive::replace::WRITING];

/// A file or folder in a folder, by the name it has there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder: bool,
    #[serde(flatten)]
    pub stamp: Stamp,
}

/// What `folder` holds, in the order of the names; `None` when it can't be read. A link is what
/// it leads to, and one that leads nowhere is left out. Hidden files are in it: the phone finds the
/// file of its tabs by it.
pub fn listed(folder: &Path) -> Option<Vec<Listed>> {
    first_listed(folder, LISTED_MOST)
}

/// The first `most` of what `folder` holds, by name: the same ones each time.
fn first_listed(folder: &Path, most: usize) -> Option<Vec<Listed>> {
    let entries = std::fs::read_dir(folder).ok()?;
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name != ".DS_Store" && !WAITING.iter().any(|end| name.ends_with(end)))
        .collect();
    names.sort();
    let one = |name: String| {
        let details = std::fs::metadata(folder.join(&name)).ok()?;
        let folder = details.is_dir();
        let stamp = if folder {
            Stamp::default()
        } else {
            Stamp::of_details(&details)?
        };
        Some(Listed {
            name,
            folder,
            stamp,
        })
    };
    Some(names.into_iter().filter_map(one).take(most).collect())
}

/// What a device is told of the folders it has in view.
pub enum Found<'a> {
    /// What the folder at a path holds, by the name the device has for it; `None` when it is not
    /// there.
    Folder(&'a str, &'a Path, Option<&'a [Listed]>),
    /// All in view was as last said when this many changes the device asked for had been made
    /// (`Views::arranged`).
    All(u64),
}

pub type ViewSink = Box<dyn Fn(Found<'_>) + Send>;

/// What one device has in view.
struct View {
    device: u64,
    /// The folders, each by the name the device has for it.
    folders: Vec<(String, PathBuf)>,
    /// What was last said of each.
    told: HashMap<String, Option<Vec<Listed>>>,
    /// Of how many of the changes the device asked for it was told (`Viewed::arranged`).
    told_arranged: u64,
    sink: ViewSink,
}

impl View {
    /// The folders were listed as `found` when `arranged` changes had been made: what differs
    /// from what was last said is said.
    fn tell(&mut self, found: &HashMap<PathBuf, Option<Vec<Listed>>>, arranged: u64) {
        for (name, path) in &self.folders {
            let Some(now) = found.get(path) else {
                continue;
            };
            if self.told.get(name) != Some(now) {
                (self.sink)(Found::Folder(name, path, now.as_deref()));
                self.told.insert(name.clone(), now.clone());
            }
        }
        if self.told_arranged != arranged {
            self.told_arranged = arranged;
            (self.sink)(Found::All(arranged));
        }
    }
}

#[derive(Default)]
struct Viewed {
    views: Vec<View>,
    /// How many of the changes each device asked for were made, or refused. One may be before the
    /// device has anything in view.
    arranged: HashMap<u64, u64>,
    /// Something may have changed since the folders were last listed.
    changed: bool,
    runs: bool,
}

type Shared = (Mutex<Viewed>, Condvar);

/// The folders devices have in view. One thread lists them, while there are any.
#[derive(Default)]
pub struct Views(Arc<Shared>);

impl Views {
    /// `device` has `folders` in view, and no others, from now on.
    pub fn show(&self, device: u64, folders: Vec<(String, PathBuf)>, sink: ViewSink) {
        let mut viewed = self.0 .0.relock();
        let before = viewed.views.iter().position(|view| view.device == device);
        let before = before.map(|at| viewed.views.swap_remove(at));
        let (mut told, told_arranged) =
            before.map_or_else(Default::default, |view| (view.told, view.told_arranged));
        told.retain(|name, _| folders.iter().any(|(shown, _)| shown == name));
        viewed.views.push(View {
            device,
            folders,
            told,
            told_arranged,
            sink,
        });
        viewed.changed = true;
        if !viewed.runs {
            let shared = Arc::clone(&self.0);
            let started = std::thread::Builder::new()
                .name("northroom-folder-views".to_owned())
                .spawn(move || list_on(&shared));
            viewed.runs = started.is_ok();
        }
        self.0 .1.notify_all();
    }

    /// A change `device` asked for was made, or refused. It shows what it asked for before it is
    /// made, so it is told when what it was told of its folders is of after that.
    pub fn arranged(&self, device: u64) {
        let mut viewed = self.0 .0.relock();
        *viewed.arranged.entry(device).or_default() += 1;
        viewed.changed = true;
        self.0 .1.notify_all();
    }

    pub fn leave(&self, device: u64) {
        let mut viewed = self.0 .0.relock();
        viewed.views.retain(|view| view.device != device);
        viewed.arranged.remove(&device);
        self.0 .1.notify_all();
    }
}

/// Lists what is in view and says what changed, until nothing is in view.
fn list_on(shared: &Arc<Shared>) {
    let (viewed, woken) = &**shared;
    let told = Arc::downgrade(shared);
    let mut watch = FolderWatch::start(move || {
        if let Some(shared) = told.upgrade() {
            shared.0.relock().changed = true;
            shared.1.notify_all();
        }
    })
    .ok();
    let mut held = viewed.relock();
    while !held.views.is_empty() {
        held.changed = false;
        let folders: Vec<PathBuf> = held
            .views
            .iter()
            .flat_map(|view| view.folders.iter().map(|(_, path)| path.clone()))
            .collect();
        let as_of = held.arranged.clone();
        drop(held);
        // Watched before they are listed, so no change falls between the two.
        let all_watched = watch
            .as_mut()
            .is_some_and(|watch| watch.watch(&folders).is_empty());
        let found = folders
            .into_iter()
            .map(|path| (path.clone(), listed(&path)))
            .collect();
        held = viewed.relock();
        for view in &mut held.views {
            let arranged = as_of.get(&view.device).copied().unwrap_or_default();
            view.tell(&found, arranged);
        }
        held = waited(held, woken, all_watched);
    }
    held.runs = false;
}

/// Waits until something in view may have changed, and a moment more for what changes with it.
fn waited<'a>(
    mut held: MutexGuard<'a, Viewed>,
    woken: &Condvar,
    all_watched: bool,
) -> MutexGuard<'a, Viewed> {
    let started = std::time::Instant::now();
    while !held.changed && !held.views.is_empty() {
        let rest = UNWATCHED_EVERY.saturating_sub(started.elapsed());
        if !all_watched && rest.is_zero() {
            break;
        }
        let rest = if all_watched { UNWATCHED_EVERY } else { rest };
        held = held_again(woken.wait_timeout(held, rest));
    }
    let soon = LISTS_EVERY
        .saturating_sub(started.elapsed())
        .max(SETTLES_IN);
    held_again(woken.wait_timeout_while(held, soon, |held| !held.views.is_empty()))
}

/// What a wait gives back, also after another thread failed while it held it (`Relock`).
fn held_again<'a>(
    waited: LockResult<(MutexGuard<'a, Viewed>, WaitTimeoutResult)>,
) -> MutexGuard<'a, Viewed> {
    waited.unwrap_or_else(PoisonError::into_inner).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    type Said = (String, Option<Vec<String>>);

    fn sink() -> (ViewSink, Receiver<Said>) {
        let (says, said) = channel();
        let sink: ViewSink = Box::new(move |found| {
            let (folder, holds) = match found {
                Found::Folder(folder, _, holds) => (folder.to_owned(), holds),
                Found::All(arranged) => (format!("all of {arranged}"), None),
            };
            let names = holds.map(|holds| {
                let names = holds.iter().map(|one| match one.folder {
                    true => format!("{}/", one.name),
                    false => format!("{} {}", one.name, one.stamp.size),
                });
                names.collect()
            });
            let _ = says.send((folder, names));
        });
        (sink, said)
    }

    fn next(said: &Receiver<Said>) -> Said {
        said.recv_timeout(Duration::from_secs(20)).expect("said")
    }

    fn holds(names: &[&str]) -> Option<Vec<String>> {
        Some(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn a_folder_in_view_is_listed_at_once_and_again_when_it_changes_or_goes() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        std::fs::write(root.join(".b.json"), "one").unwrap();
        std::fs::write(root.join(".b.json.nrwrite"), "half").unwrap();
        std::fs::create_dir(root.join("a")).unwrap();
        let views = Views::default();
        let (sink, said) = sink();
        let shown = vec![
            (String::new(), root.clone()),
            ("a".to_owned(), root.join("a")),
        ];
        views.show(1, shown, sink);
        assert_eq!(next(&said), (String::new(), holds(&[".b.json 3", "a/"])));
        assert_eq!(next(&said), ("a".to_owned(), holds(&[])));
        std::fs::write(root.join(".b.json"), "three").unwrap();
        assert_eq!(next(&said), (String::new(), holds(&[".b.json 5", "a/"])));
        std::fs::remove_dir(root.join("a")).unwrap();
        let mut both = [next(&said), next(&said)];
        both.sort();
        assert_eq!(both[0], (String::new(), holds(&[".b.json 5"])));
        assert_eq!(both[1], ("a".to_owned(), None));
    }

    #[test]
    fn a_folder_that_is_not_there_yet_is_listed_once_it_is_made() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let views = Views::default();
        let (sink, said) = sink();
        // Nothing tells of `a/b`: the folder it is made in is not in view.
        let shown = vec![
            (String::new(), root.clone()),
            ("a/b".to_owned(), root.join("a/b")),
        ];
        views.show(1, shown, sink);
        assert_eq!(next(&said), (String::new(), holds(&[])));
        assert_eq!(next(&said), ("a/b".to_owned(), None));
        std::fs::create_dir(root.join("a")).unwrap();
        assert_eq!(next(&said), (String::new(), holds(&["a/"])));
        std::fs::create_dir(root.join("a/b")).unwrap();
        assert_eq!(next(&said), ("a/b".to_owned(), holds(&[])));
    }

    #[test]
    fn of_a_folder_too_full_the_first_by_name_are_listed() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["d", "b", "a", "c"] {
            std::fs::write(folder.path().join(name), name).unwrap();
        }
        let first = first_listed(folder.path(), 2).unwrap();
        let names: Vec<_> = first.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn after_a_change_it_asked_for_a_device_is_told_when_it_was_told_all_of_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let views = Views::default();
        let (sink, said) = sink();
        views.show(1, vec![(String::new(), root.clone())], sink);
        assert_eq!(next(&said), (String::new(), holds(&[])));
        views.arranged(1);
        let all_of = |count: u64| (format!("all of {count}"), None);
        assert_eq!(next(&said), all_of(1), "refused");
        std::fs::write(root.join("a.txt"), "one").unwrap();
        views.arranged(1);
        assert_eq!(next(&said), (String::new(), holds(&["a.txt 3"])));
        assert_eq!(next(&said), all_of(2));
        views.leave(1);
        std::fs::write(root.join("b.txt"), "one").unwrap();
        assert!(said.recv_timeout(Duration::from_millis(500)).is_err());
        // One made before the device has anything in view counts too.
        views.arranged(2);
        let (sink, said) = self::sink();
        views.show(2, vec![(String::new(), root)], sink);
        assert_eq!(next(&said), (String::new(), holds(&["a.txt 3", "b.txt 3"])));
        assert_eq!(next(&said), all_of(1));
    }
}
