//! The part of the sessions list for the computers this one paired with (`remote::reach`):
//! under each computer's name, the entry that starts a terminal there, the sessions running
//! there, and its drive. Choosing a session opens it in a terminal here. The drive is a folder
//! that opens in place: a folder in it holds the entry that starts a session in that folder,
//! and a file is copied here and opened.

use super::Entry;
use crate::glyph::Glyph;
use crate::remote::reach::{FarRow, Seen, Standing};
use crate::strings::{self, key};

/// The id prefix of the entry that starts a terminal on a computer, before the computer's key.
const START_ENTRY: &str = "far-start:";
/// The id prefix of a session's row, before the computer's key, a colon and the session.
const SESSION_ENTRY: &str = "far-session:";

/// The id prefix of a folder's row, before the computer's key, a colon and the folder's id
/// there, which is empty for the drive itself.
const FOLDER_ENTRY: &str = "far-folder:";
/// The id prefix of the entry that starts a terminal in a folder, before what `FOLDER_ENTRY`
/// is before.
const START_IN_ENTRY: &str = "far-start-in:";
/// The id prefix of a file's row, before the computer's key, a colon and the file's id there.
const FILE_ENTRY: &str = "far-file:";

/// What a chosen entry of this part asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Chosen<'a> {
    /// A new terminal on the computer with this key.
    Start(&'a str),
    /// The session (second) of the computer with this key (first), shown here.
    Session(&'a str, &'a str),
    /// The folder (second) of the computer with this key (first) opens in place, or closes.
    Folder(&'a str, &'a str),
    /// A new terminal in the folder (second) of the computer with this key (first).
    StartIn(&'a str, &'a str),
    /// The file (second) of the computer with this key (first), copied here and opened.
    File(&'a str, &'a str),
}

/// A row of this part: its entry, and how many open folders it is inside.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub entry: Entry,
    pub depth: u32,
    /// For a session's row: the name of its agent's mark among the app's pictures, or empty,
    /// and what it is doing, as a `terminal::activity` number. A row with a number is drawn
    /// with a session's mark, as the sessions of this computer are.
    pub logo: &'static str,
    pub activity: u32,
}

impl Placed {
    fn top(entry: Entry) -> Self {
        Self::inside(entry, 0)
    }

    fn inside(entry: Entry, depth: u32) -> Self {
        Self {
            entry,
            depth,
            logo: "",
            activity: 0,
        }
    }
}

/// The mark of the agent a computer calls `label` (`Agent::label`); empty for none, or for
/// one whose mark is not shown.
fn logo_of(label: &str) -> &'static str {
    use crate::terminal::agent::Agent;
    let agent = Agent::ALL.into_iter().find(|agent| agent.label() == label);
    agent.and_then(Agent::logo).unwrap_or("")
}

/// What entry `id` asks for; `None` when it is not of this part.
pub fn chosen(id: &str) -> Option<Chosen<'_>> {
    if let Some(key) = id.strip_prefix(START_ENTRY) {
        return Some(Chosen::Start(key));
    }
    // A key is hex, so the first colon ends it whatever the session or file is called.
    let after = |prefix: &str| id.strip_prefix(prefix)?.split_once(':');
    if let Some((key, session)) = after(SESSION_ENTRY) {
        return Some(Chosen::Session(key, session));
    }
    if let Some((key, folder)) = after(FOLDER_ENTRY) {
        return Some(Chosen::Folder(key, folder));
    }
    if let Some((key, folder)) = after(START_IN_ENTRY) {
        return Some(Chosen::StartIn(key, folder));
    }
    let (key, file) = after(FILE_ENTRY)?;
    Some(Chosen::File(key, file))
}

/// A computer's heading: its name, and how it stands while it is not connected.
fn heading(computer: &Seen, language: &str) -> Entry {
    let standing = match computer.standing {
        Standing::Connected => return Entry::label(computer.name.clone()),
        Standing::Connecting => key::COMPUTER_CONNECTING,
        Standing::OutOfReach => key::COMPUTER_OUT_OF_REACH,
        Standing::SettingUp => key::COMPUTER_SETTING_UP,
    };
    Entry::label(format!(
        "{} · {}",
        computer.name,
        strings::text(language, standing)
    ))
}

/// A computer's rows: its heading, then, while it is connected, the entry that starts a
/// terminal there, its sessions, each with what it is doing under its name, and its drive.
fn rows(computer: &Seen, language: &str) -> Vec<Placed> {
    let mut rows = vec![Placed::top(heading(computer, language))];
    if computer.standing != Standing::Connected {
        rows.extend(why_row(computer, language));
        return rows;
    }
    let start = strings::text(language, key::MENU_NEW_TERMINAL);
    rows.push(Placed::top(
        Entry::item(format!("{START_ENTRY}{}", computer.key), start).icon(Glyph::TerminalPlus),
    ));
    rows.extend(computer.sessions.iter().map(|session| {
        let id = format!("{SESSION_ENTRY}{}:{}", computer.key, session.id);
        let activity = crate::terminal::activity::Activity::named(&session.activity);
        Placed {
            logo: logo_of(&session.agent),
            activity: activity.map_or(0, |activity| activity.number()),
            ..Placed::top(
                Entry::item(id, session.name.clone())
                    .icon(Glyph::Monitor)
                    .detail(session.doing.clone()),
            )
        }
    }));
    for file in &computer.files {
        rows.push(file_row(computer, file));
        // The drive's own folder has the computer's row for this.
        if file.open && file.depth > 0 && computer.starts_in {
            let id = format!("{START_IN_ENTRY}{}:{}", computer.key, file.id);
            let entry = Entry::item(id, start).icon(Glyph::TerminalPlus);
            rows.push(Placed::inside(entry, file.depth + 1));
        }
    }
    rows.extend(note_rows(computer, language));
    rows
}

/// The row that says why `computer` is out of reach, in the words of what failed, such as
/// ssh's; none when it is not out of reach or nothing said why.
fn why_row(computer: &Seen, language: &str) -> Option<Placed> {
    if computer.standing != Standing::OutOfReach || computer.why.is_empty() {
        return None;
    }
    let why = match computer.why.strip_prefix(crate::remote::install::NEEDS) {
        Some(library) => strings::text(language, key::COMPUTER_NEEDS).replace("{name}", library),
        None => computer.why.clone(),
    };
    Some(Placed::top(Entry::label(why)))
}

/// The rows that name `computer`'s files that were not copied here, not sent there, or
/// changed on both sides.
fn note_rows(computer: &Seen, language: &str) -> Vec<Placed> {
    let mut rows = Vec::new();
    if !computer.not_copied.is_empty() {
        let words = strings::text(language, key::COMPUTER_NOT_COPIED)
            .replace("{name}", &computer.not_copied);
        rows.push(Placed::top(Entry::label(words)));
    }
    let notes = [
        (
            key::COMPUTER_NOT_SENT,
            std::slice::from_ref(&computer.not_sent),
        ),
        (key::COMPUTER_BOTH_CHANGED, computer.both_changed.as_slice()),
    ];
    for (words, names) in notes {
        for name in names.iter().filter(|name| !name.is_empty()) {
            let words = strings::text(language, words).replace("{name}", name);
            rows.push(Placed::top(Entry::label(words)));
        }
    }
    rows
}

/// The row of one file or folder of `computer`'s drive.
fn file_row(computer: &Seen, file: &FarRow) -> Placed {
    let (prefix, glyph) = match (file.folder, file.open) {
        (true, true) => (FOLDER_ENTRY, Glyph::FolderOpen),
        (true, false) => (FOLDER_ENTRY, Glyph::Folder),
        (false, _) => (FILE_ENTRY, Glyph::File),
    };
    let id = format!("{prefix}{}:{}", computer.key, file.id);
    Placed::inside(Entry::item(id, file.name.clone()).icon(glyph), file.depth)
}

/// The paired `computers`' rows, one computer after another.
pub fn entries(computers: &[Seen], language: &str) -> Vec<Placed> {
    computers
        .iter()
        .flat_map(|computer| rows(computer, language))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::reach::FarSession;

    fn computer(standing: Standing) -> Seen {
        Seen {
            key: "ab12".to_owned(),
            name: "Desktop".to_owned(),
            standing,
            sessions: vec![FarSession {
                id: "s:1".to_owned(),
                name: "Build".to_owned(),
                doing: "Running the tests".to_owned(),
                ..Default::default()
            }],
            why: String::new(),
            ends: false,
            files: Vec::new(),
            starts_in: true,
            not_copied: String::new(),
            not_sent: String::new(),
            both_changed: Vec::new(),
        }
    }

    fn listed(computers: &[Seen]) -> Vec<(String, String)> {
        entries(computers, "en")
            .into_iter()
            .map(|placed| (placed.entry.id, placed.entry.title))
            .collect()
    }

    #[test]
    fn a_connected_computer_lists_a_new_terminal_and_its_sessions_under_its_name() {
        let listed = listed(&[computer(Standing::Connected)]);
        let pair = |id: &str, title: &str| (id.to_owned(), title.to_owned());
        assert_eq!(
            listed,
            [
                pair("", "Desktop"),
                pair("far-start:ab12", "New session"),
                pair("far-session:ab12:s:1", "Build"),
            ]
        );
        assert_eq!(chosen("far-start:ab12"), Some(Chosen::Start("ab12")));
        // A session's own name may hold a colon; the key never does.
        assert_eq!(
            chosen("far-session:ab12:s:1"),
            Some(Chosen::Session("ab12", "s:1"))
        );
        assert_eq!(chosen("session:ab12"), None);

        // A session's row carries its agent's mark and what it is doing, as that computer
        // says them.
        let mut busy = computer(Standing::Connected);
        busy.sessions[0].agent = "Claude Code".to_owned();
        busy.sessions[0].activity = "needs-you".to_owned();
        let rows = entries(&[busy], "en");
        assert_eq!((rows[2].logo, rows[2].activity), ("claude-code", 4));
        assert_eq!((rows[1].logo, rows[1].activity), ("", 0));
    }

    #[test]
    fn a_computer_that_is_not_connected_says_so_and_lists_nothing_to_choose() {
        let away = listed(&[computer(Standing::OutOfReach)]);
        assert_eq!(away, [(String::new(), "Desktop · Out of reach".to_owned())]);
        let connecting = listed(&[computer(Standing::Connecting)]);
        assert_eq!(connecting[0].1, "Desktop · Connecting…");
        let setting_up = listed(&[computer(Standing::SettingUp)]);
        assert_eq!(setting_up[0].1, "Desktop · Setting up…");
        // A machine SSH could not reach says why under its name.
        let refused = Seen {
            why: "Permission denied (publickey).".to_owned(),
            ..computer(Standing::OutOfReach)
        };
        let titles: Vec<String> = listed(&[refused]).into_iter().map(|row| row.1).collect();
        assert_eq!(
            titles,
            ["Desktop · Out of reach", "Permission denied (publickey)."]
        );
        let needs = Seen {
            why: "needs:libsqlite3.so.0".to_owned(),
            ..computer(Standing::OutOfReach)
        };
        assert_eq!(listed(&[needs])[1].1, "Install libsqlite3.so.0 there");
        assert!(listed(&[]).is_empty());
    }

    #[test]
    fn a_computer_s_drive_is_a_folder_that_opens_in_place_under_its_sessions() {
        let row = |id: &str, name: &str, folder: bool, open: bool, depth: u32| FarRow {
            id: id.to_owned(),
            name: name.to_owned(),
            folder,
            open,
            depth,
        };
        let mut desktop = computer(Standing::Connected);
        desktop.files = vec![
            row("", "Work", true, true, 0),
            row("f:1", "site", true, true, 1),
            row("p2", "index.html", false, false, 2),
            row("p1", "Notes", false, false, 1),
        ];
        desktop.not_copied = "Big.mov".to_owned();
        desktop.not_sent = "Locked.md".to_owned();
        desktop.both_changed = vec!["Plan.md".to_owned()];
        let placed: Vec<(String, String, u32)> = entries(&[desktop.clone()], "en")
            .into_iter()
            .skip(3)
            .map(|placed| (placed.entry.id, placed.entry.title, placed.depth))
            .collect();
        let at = |id: &str, title: &str, depth: u32| (id.to_owned(), title.to_owned(), depth);
        assert_eq!(
            placed,
            [
                at("far-folder:ab12:", "Work", 0),
                at("far-folder:ab12:f:1", "site", 1),
                // An open folder starts with the row that starts a session in it.
                at("far-start-in:ab12:f:1", "New session", 2),
                at("far-file:ab12:p2", "index.html", 2),
                at("far-file:ab12:p1", "Notes", 1),
                at("", "Big.mov could not be copied here", 0),
                at("", "Locked.md could not be saved there", 0),
                at("", "Plan.md changed here and there", 0),
            ]
        );
        assert_eq!(chosen("far-folder:ab12:"), Some(Chosen::Folder("ab12", "")));
        assert_eq!(
            chosen("far-folder:ab12:f:1"),
            Some(Chosen::Folder("ab12", "f:1"))
        );
        assert_eq!(
            chosen("far-start-in:ab12:f:1"),
            Some(Chosen::StartIn("ab12", "f:1"))
        );
        assert_eq!(chosen("far-file:ab12:p2"), Some(Chosen::File("ab12", "p2")));

        // A computer that takes no folder with `start` has no such row.
        desktop.starts_in = false;
        let ids: Vec<String> = listed(&[desktop]).into_iter().map(|row| row.0).collect();
        assert!(!ids.iter().any(|id| id.starts_with("far-start-in:")));
    }
}
