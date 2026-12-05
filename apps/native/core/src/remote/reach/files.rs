//! What this computer knows of another computer's drive: the folders it has listed, which of
//! them the person has open, and the rows that makes under the computer's name. Only open
//! folders are listed, and listed again while they are open, so the rows follow what an agent
//! there writes.

use crate::remote::protocol::Stamp;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

/// The deepest a folder is shown under the drive, against folders that hold themselves.
const DEPTH_MOST: u32 = 24;

/// A file or folder on another computer, as that computer lists it (`protocol::Item`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct FarItem {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub extension: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    /// When it was last written; `None` from a computer that does not say.
    #[serde(default)]
    pub changed: Option<u64>,
}

/// Whether `name` is one name in a folder, and so safe as a name here.
pub(super) fn plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// Where a file known by its folders' names and its own is, in what was listed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    /// The folders on the way that are known, the drive's own first, as a `list` names them:
    /// listing them again says whether the file changed, and leads to the next.
    pub lists: Vec<Option<String>>,
    /// The file, once every folder on the way was listed.
    pub item: Option<FarItem>,
    /// A folder on the way, or the file, is not where it was.
    pub gone: bool,
}

impl FarItem {
    pub fn is_folder(&self) -> bool {
        self.kind == "folder"
    }

    /// The name a copy of the file has here: a page is listed without its extension. `None`
    /// for a name that is not one name in a folder.
    pub fn file_name(&self) -> Option<String> {
        let name = match (&self.extension, self.kind.as_str()) {
            (Some(extension), "page") => format!("{}.{extension}", self.name),
            _ => self.name.clone(),
        };
        plain(&name).then_some(name)
    }

    /// The file's size and when it was written, from a computer that says both.
    pub fn stamp(&self) -> Option<Stamp> {
        Some(Stamp {
            size: self.size?,
            changed: self.changed?,
        })
    }
}

/// One row of a computer's drive, as the sidebar lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FarRow {
    /// The file's or folder's id there; empty for the drive itself.
    pub id: String,
    pub name: String,
    pub folder: bool,
    /// A folder whose files are listed under it.
    pub open: bool,
    /// How many open folders it is inside; 0 for the drive itself.
    pub depth: u32,
}

/// A computer's drive as far as it was listed. The drive's own folder is the empty id.
#[derive(Default)]
pub(super) struct Files {
    /// The drive's name there; empty until it was listed once.
    name: String,
    listed: HashMap<String, Vec<FarItem>>,
    open: HashSet<String>,
}

impl Files {
    /// Takes `folder`'s listing. Whether it differs from what was known.
    pub(super) fn took(
        &mut self,
        folder: Option<String>,
        name: String,
        items: Vec<FarItem>,
    ) -> bool {
        let id = folder.unwrap_or_default();
        let renamed = id.is_empty() && std::mem::replace(&mut self.name, name.clone()) != name;
        let changed = self.listed.get(&id) != Some(&items);
        if changed {
            self.listed.insert(id, items);
        }
        renamed || changed
    }

    /// `folder` is no longer there: it is closed and holds nothing. Whether that changed
    /// anything.
    pub(super) fn gone(&mut self, folder: Option<String>) -> bool {
        let id = folder.unwrap_or_default();
        self.listed.remove(&id).is_some() | self.open.remove(&id)
    }

    /// Opens `folder` when it is closed and closes it when it is open. Whether it is open now.
    pub(super) fn toggle(&mut self, folder: &str) -> bool {
        if self.open.remove(folder) {
            return false;
        }
        self.open.insert(folder.to_owned());
        true
    }

    /// The folders to list now, as a `list` names them: every open one, and the drive's own
    /// while its name is not known.
    pub(super) fn wanted(&self) -> Vec<Option<String>> {
        let mut wanted: Vec<Option<String>> = self
            .open
            .iter()
            .map(|id| Some(id.clone()).filter(|id| !id.is_empty()))
            .collect();
        if self.name.is_empty() && !self.open.contains("") {
            wanted.push(None);
        }
        wanted
    }

    /// The listed file or folder with `id`.
    pub(super) fn item(&self, id: &str) -> Option<FarItem> {
        self.listed
            .values()
            .flatten()
            .find(|item| item.id == id)
            .cloned()
    }

    /// The names of the folders the file or folder `id` is in, from the top of the drive.
    pub(super) fn trail_of(&self, id: &str) -> Option<Vec<String>> {
        self.trail(id, 0)
    }

    fn trail(&self, id: &str, depth: u32) -> Option<Vec<String>> {
        let holds = |items: &Vec<FarItem>| items.iter().any(|item| item.id == id);
        let folder = self.listed.iter().find(|(_, items)| holds(items))?.0;
        if folder.is_empty() {
            return Some(Vec::new());
        }
        if depth >= DEPTH_MOST {
            return None;
        }
        let mut trail = self.trail(folder, depth + 1)?;
        trail.push(self.item(folder)?.name);
        Some(trail)
    }

    /// Where the file called `name` in the folders called `trail` is now (`Found`).
    pub(super) fn find(&self, trail: &[String], name: &str) -> Found {
        let mut found = Found {
            lists: vec![None],
            ..Found::default()
        };
        let mut folder = String::new();
        for step in trail {
            let Some(items) = self.listed.get(&folder) else {
                return found;
            };
            let next = items
                .iter()
                .find(|item| item.is_folder() && item.name == *step);
            let Some(next) = next else {
                found.gone = true;
                return found;
            };
            folder = next.id.clone();
            found.lists.push(Some(folder.clone()));
        }
        if let Some(items) = self.listed.get(&folder) {
            let named =
                |item: &&FarItem| !item.is_folder() && item.file_name().as_deref() == Some(name);
            found.item = items.iter().find(named).cloned();
            found.gone = found.item.is_none();
        }
        found
    }

    /// Forgets what every folder holds: the link ended, and what was listed is no longer
    /// known to be so. The folders stay open, and are listed again when it is back.
    pub(super) fn forget_listed(&mut self) {
        self.listed.clear();
    }

    /// The rows: the drive, then under it, while it is open, what it holds, each open folder's
    /// files under it. Nothing until the drive was listed. A terminal's file is not a row: its
    /// session is listed with the sessions.
    pub(super) fn rows(&self) -> Vec<FarRow> {
        if self.name.is_empty() {
            return Vec::new();
        }
        let open = self.open.contains("");
        let mut rows = vec![FarRow {
            id: String::new(),
            name: self.name.clone(),
            folder: true,
            open,
            depth: 0,
        }];
        if open {
            self.rows_in("", 1, &mut rows);
        }
        rows
    }

    fn rows_in(&self, folder: &str, depth: u32, rows: &mut Vec<FarRow>) {
        let Some(items) = self.listed.get(folder) else {
            return;
        };
        for item in items.iter().filter(|item| item.kind != "terminal") {
            let open = item.is_folder() && depth < DEPTH_MOST && self.open.contains(&item.id);
            rows.push(FarRow {
                id: item.id.clone(),
                name: item.name.clone(),
                folder: item.is_folder(),
                open,
                depth,
            });
            if open {
                self.rows_in(&item.id, depth + 1, rows);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str, kind: &str) -> FarItem {
        FarItem {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            extension: None,
            size: None,
            changed: None,
        }
    }

    fn drawn(files: &Files) -> Vec<String> {
        files
            .rows()
            .iter()
            .map(|row| {
                let mark = match (row.folder, row.open) {
                    (true, true) => "v ",
                    (true, false) => "> ",
                    (false, _) => "",
                };
                format!("{}{mark}{}", "  ".repeat(row.depth as usize), row.name)
            })
            .collect()
    }

    #[test]
    fn a_drive_is_one_closed_row_until_it_is_opened_and_then_lists_what_its_open_folders_hold() {
        let mut files = Files::default();
        assert!(files.rows().is_empty());
        assert_eq!(files.wanted(), [None], "its name is asked for first");
        let top = vec![
            item("f1", "site", "folder"),
            item("p1", "Notes", "page"),
            item("t1", "Terminal", "terminal"),
        ];
        assert!(files.took(None, "Work".to_owned(), top.clone()));
        assert!(!files.took(None, "Work".to_owned(), top), "the same again");
        assert_eq!(drawn(&files), ["> Work"]);
        assert!(
            files.wanted().is_empty(),
            "a closed drive is not listed again"
        );

        assert!(files.toggle(""));
        assert_eq!(drawn(&files), ["v Work", "  > site", "  Notes"]);
        assert!(files.toggle("f1"));
        // Open, and empty until that computer answers.
        assert_eq!(drawn(&files), ["v Work", "  v site", "  Notes"]);
        let inside = vec![item("p2", "index.html", "file")];
        assert!(files.took(Some("f1".to_owned()), "site".to_owned(), inside));
        assert_eq!(
            drawn(&files),
            ["v Work", "  v site", "    index.html", "  Notes"]
        );
        let mut wanted = files.wanted();
        wanted.sort();
        assert_eq!(wanted, [None, Some("f1".to_owned())]);
        assert_eq!(files.item("p2").unwrap().name, "index.html");

        // A folder deleted there closes; closing the drive hides the rest.
        assert!(files.gone(Some("f1".to_owned())));
        assert_eq!(drawn(&files), ["v Work", "  > site", "  Notes"]);
        assert!(!files.toggle(""));
        assert_eq!(drawn(&files), ["> Work"]);
    }

    #[test]
    fn a_file_is_found_again_by_its_folders_names_one_listing_at_a_time() {
        let mut files = Files::default();
        let trail = ["site".to_owned(), "css".to_owned()];
        // Nothing is listed: the drive's own folder is asked for first.
        assert_eq!(files.find(&trail, "main.css").lists, [None]);
        files.took(None, "Work".to_owned(), vec![item("f1", "site", "folder")]);
        let found = files.find(&trail, "main.css");
        assert_eq!(found.lists, [None, Some("f1".to_owned())]);
        assert!(found.item.is_none() && !found.gone);
        let inside = vec![item("f2", "css", "folder")];
        files.took(Some("f1".to_owned()), "site".to_owned(), inside);
        let sheets = vec![
            item("c1", "main.css", "file"),
            item("c2", "main.css", "folder"),
        ];
        files.took(Some("f2".to_owned()), "css".to_owned(), sheets);
        let found = files.find(&trail, "main.css");
        assert_eq!(found.item.unwrap().id, "c1");
        assert_eq!(files.trail_of("c1").unwrap(), trail);
        assert!(files.trail_of("f1").unwrap().is_empty());
        // A file or folder that is no longer there is gone, not waited for.
        assert!(files.find(&trail, "other.css").gone);
        assert!(files.find(&["docs".to_owned()], "main.css").gone);
        // Once the link ended nothing is known, and the folders stay open.
        files.toggle("");
        files.forget_listed();
        let unknown = files.find(&trail, "main.css");
        assert_eq!(unknown.lists, [None]);
        assert!(unknown.item.is_none() && !unknown.gone);
        assert_eq!(drawn(&files), ["v Work"]);
    }

    #[test]
    fn a_copy_is_named_as_the_file_is_there_and_never_leaves_its_folder() {
        let page = FarItem {
            extension: Some("md".to_owned()),
            ..item("p", "Notes", "page")
        };
        assert_eq!(page.file_name().as_deref(), Some("Notes.md"));
        let picture = FarItem {
            extension: Some("png".to_owned()),
            ..item("i", "shot.png", "image")
        };
        assert_eq!(picture.file_name().as_deref(), Some("shot.png"));
        assert_eq!(item("x", "../secrets", "file").file_name(), None);
        assert_eq!(item("x", "..", "file").file_name(), None);
        assert_eq!(item("x", "", "file").file_name(), None);
    }
}
