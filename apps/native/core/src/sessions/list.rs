//! The sidebar's sessions list, under the tree: everything there is to do with sessions, with
//! nothing to open first. Its first row starts a session. Under it come the open sessions of
//! the space shown, or all of them while the whole drive is shown, under a heading for what they
//! are doing, the ones that need the person first (`sessions::grouped`), then each paired
//! computer under its name with the row that starts a terminal there and the sessions running
//! there.
//!
//! A row that is not an open session is a sessions menu entry (`menus::Entry`): a press runs
//! its id and its X runs what ends it, as choosing it in a menu does (`menus::ffi`).

use crate::glyph::Glyph;
use crate::menus::{Entry, Kind as EntryKind};
use crate::terminal::activity::Activity;
use crate::window::{SESSIONS_INSET, SESSION_HEADING_HEIGHT, SESSION_ROW_HEIGHT};

/// What a row of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Starts a session with what was started last; a right click lists what it can start.
    Start,
    /// An open session: a press shows it, and it is selected with others.
    Session,
    /// Words over the rows after it, which take no press.
    Heading,
    /// A sessions menu entry: a paired computer's row.
    Entry,
}

/// A row of the sidebar's sessions list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: Kind,
    /// An open session's terminal file; empty for any other row.
    pub id: String,
    /// The sessions menu entry a press runs; empty for a heading and for the row that starts a
    /// session, which the shell runs as the menu bar's.
    pub entry: String,
    /// The sessions menu entry its X runs; empty for a row with no X.
    pub ends: String,
    /// What it says: a session's task or name, as on its tab (`sessions::heading_of`).
    pub words: String,
    /// The glyph in its slot, for a row with no mark.
    pub glyph: Option<Glyph>,
    /// The name of its agent's mark among the app's pictures; empty for none.
    pub logo: &'static str,
    /// What an open session is doing, as a row's `terminal::activity` number; 0 for any other.
    pub activity: u32,
    /// What an open session's agent left running in the background, in words
    /// (`sessions::jobs_words`); empty for none. The row has a still mark at its end for it,
    /// and says the words while the pointer rests on it.
    pub left: String,
    /// The active tab shows it.
    pub shown: bool,
    /// Drawn in the muted colour: not something running here now.
    pub quiet: bool,
    /// How many open folders it is inside, for a row of another computer's drive; 0 for any
    /// other. The row is drawn that many steps in.
    pub depth: u32,
}

impl Row {
    fn plain(kind: Kind, words: &str) -> Self {
        Self {
            kind,
            id: String::new(),
            entry: String::new(),
            ends: String::new(),
            words: words.to_owned(),
            glyph: None,
            logo: "",
            activity: 0,
            left: String::new(),
            shown: false,
            quiet: false,
            depth: 0,
        }
    }

    /// The row that starts a session, saying `words`.
    pub fn start(words: &str) -> Self {
        Self {
            glyph: Some(Glyph::Plus),
            ..Self::plain(Kind::Start, words)
        }
    }

    /// The row of the open session of terminal file `id`, saying `words`. Its X ends it
    /// (`ends`).
    pub fn session(id: &str, words: String, ends: String) -> Self {
        Self {
            id: id.to_owned(),
            words,
            ends,
            ..Self::plain(Kind::Session, "")
        }
    }

    /// The words over the open sessions doing `activity` (a `terminal::activity` number).
    pub fn heading(words: &str, activity: u32) -> Self {
        Self {
            activity,
            quiet: true,
            ..Self::plain(Kind::Heading, words)
        }
    }

    /// How tall the row is: a heading is shorter than a row that takes a press.
    pub fn tall(&self) -> f64 {
        if self.kind == Kind::Heading {
            SESSION_HEADING_HEIGHT
        } else {
            SESSION_ROW_HEIGHT
        }
    }

    /// The row of sessions menu entry `entry`: a label is a heading, anything else runs the
    /// entry. `logo` is the mark of the agent it would run, or empty.
    pub fn of(entry: &Entry, logo: &'static str) -> Self {
        let kind = match entry.kind {
            EntryKind::Label => Kind::Heading,
            EntryKind::Item | EntryKind::Separator => Kind::Entry,
        };
        Self {
            entry: entry.id.clone(),
            ends: entry.ends.clone(),
            glyph: entry.icon,
            logo,
            quiet: true,
            ..Self::plain(kind, &entry.title)
        }
    }
}

/// Whether a session among `rows` needs the person, other than one the active tab shows: what a
/// sidebar that is put away would have said.
pub fn needs_elsewhere(rows: &[Row]) -> bool {
    rows.iter().any(|row| {
        row.kind == Kind::Session && row.activity == Activity::NeedsYou.number() && !row.shown
    })
}

/// The open sessions as rows, each group under a heading that says what its sessions are
/// doing (`sessions::grouped`, with each session as its row).
pub fn headed(groups: Vec<(Row, Vec<Row>)>) -> Vec<Row> {
    groups
        .into_iter()
        .flat_map(|(heading, sessions)| std::iter::once(heading).chain(sessions))
        .collect()
}

/// The list's rows: the one that starts a session, the open `sessions`, then the `others`
/// (the paired computers, each under its name).
pub fn rows(start: Row, sessions: Vec<Row>, others: Vec<Row>) -> Vec<Row> {
    let mut rows = vec![start];
    rows.extend(sessions);
    rows.extend(others);
    rows
}

/// `after` with its sessions kept where `before` lists them, each under the heading it was
/// under, so no row moves from under the pointer while it is on the list: a session's mark
/// says at once what it now does, and its row goes to its new heading when the pointer leaves.
/// `after` as it is when a session started or ended, or any other row changed.
pub fn held(before: &[Row], after: Vec<Row>) -> Vec<Row> {
    let moves = |row: &&Row| matches!(row.kind, Kind::Session | Kind::Heading);
    let ids = |rows: &[Row]| {
        let sessions = rows.iter().filter(|row| row.kind == Kind::Session);
        let mut ids: Vec<String> = sessions.map(|row| row.id.clone()).collect();
        ids.sort();
        ids
    };
    let rest = |rows: &[Row]| -> Vec<Row> {
        let stays = rows.iter().filter(|row| !moves(row));
        stays.cloned().collect()
    };
    if ids(before) != ids(&after) || rest(before) != rest(&after) {
        return after;
    }
    let now = |was: &Row| {
        let same = |row: &&Row| row.id == was.id && row.kind == was.kind;
        after.iter().find(same).cloned()
    };
    before
        .iter()
        .map(|was| match was.kind {
            Kind::Session => now(was).unwrap_or_else(|| was.clone()),
            Kind::Start | Kind::Heading | Kind::Entry => was.clone(),
        })
        .collect()
}

/// How far under the list's top row `row` of `rows` starts, the inset above the first one
/// included; with `row` past the last, where the rows end.
pub fn top_of(rows: &[Row], row: usize) -> f64 {
    SESSIONS_INSET + rows.iter().take(row).map(Row::tall).sum::<f64>()
}

/// How tall `rows` are with the insets above and below them; nothing with no rows
/// (`window::sessions_list_height`).
pub fn height(rows: &[Row]) -> f64 {
    if rows.is_empty() {
        0.0
    } else {
        top_of(rows, rows.len()) + SESSIONS_INSET
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sessions_are_under_a_heading_for_what_they_are_doing() {
        let session = |id: &str| Row::session(id, id.to_owned(), String::new());
        let listed = headed(vec![
            (Row::heading("Needs you", 4), vec![session("a")]),
            (Row::heading("Working", 3), vec![session("b"), session("c")]),
        ]);
        let said: Vec<(Kind, &str)> = listed
            .iter()
            .map(|row| (row.kind, row.words.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                (Kind::Heading, "Needs you"),
                (Kind::Session, "a"),
                (Kind::Heading, "Working"),
                (Kind::Session, "b"),
                (Kind::Session, "c"),
            ]
        );
        // A heading takes no press and ends nothing.
        assert!(listed[0].entry.is_empty() && listed[0].ends.is_empty() && listed[0].quiet);
        // It says which sessions it is over, and is shorter than they are.
        assert_eq!((listed[0].activity, listed[2].activity), (4, 3));
        assert_eq!((top_of(&listed, 1), top_of(&listed, 2)), (26.0, 56.0));
        assert_eq!(height(&listed), 6.0 + 2.0 * 20.0 + 3.0 * 30.0 + 6.0);
    }

    #[test]
    fn a_session_that_needs_the_person_is_told_of_unless_the_active_tab_shows_it() {
        let session = |activity: Activity, shown: bool| Row {
            activity: activity.number(),
            shown,
            ..Row::session("a", String::new(), String::new())
        };
        let heading = Row::heading("Needs you", Activity::NeedsYou.number());
        let told = |rows: &[Row]| needs_elsewhere(rows);
        assert!(!told(&[]));
        assert!(
            !told(std::slice::from_ref(&heading)),
            "a heading waits for nobody"
        );
        assert!(!told(&[
            session(Activity::Working, false),
            session(Activity::Finished, false)
        ]));
        assert!(
            !told(&[heading.clone(), session(Activity::NeedsYou, true)]),
            "it is in sight"
        );
        assert!(told(&[
            heading,
            session(Activity::NeedsYou, true),
            session(Activity::NeedsYou, false)
        ]));
    }

    #[test]
    fn a_session_keeps_its_place_under_the_pointer_until_one_starts_or_ends() {
        let session = |id: &str, activity: u32| Row {
            activity,
            ..Row::session(id, id.to_owned(), String::new())
        };
        let (finished, idle) = (Row::heading("Finished", 2), Row::heading("Idle", 1));
        let list = |sessions: Vec<Row>| rows(Row::start("New session"), sessions, Vec::new());
        let before = list(headed(vec![(
            finished.clone(),
            vec![session("a", 2), session("b", 2)],
        )]));
        // The first one is seen: it is idle now, and would go under its own heading.
        let after = list(headed(vec![
            (finished.clone(), vec![session("b", 2)]),
            (idle.clone(), vec![session("a", 1)]),
        ]));
        // Held, it stays where it was, and its mark says it is idle.
        let said = |rows: &[Row]| -> Vec<(String, u32)> {
            let said = rows.iter().skip(1);
            said.map(|row| (row.words.clone(), row.activity)).collect()
        };
        let own = |said: &[(&str, u32)]| -> Vec<(String, u32)> {
            said.iter()
                .map(|(words, mark)| ((*words).to_owned(), *mark))
                .collect()
        };
        assert_eq!(
            said(&held(&before, after.clone())),
            own(&[("Finished", 2), ("a", 1), ("b", 2)])
        );
        // A session that ended, or a new one, lists them as they are.
        let ended = list(headed(vec![(idle.clone(), vec![session("a", 1)])]));
        assert_eq!(held(&before, ended.clone()), ended);
        let started = list(headed(vec![
            (finished, vec![session("b", 2), session("c", 2)]),
            (idle, vec![session("a", 1)]),
        ]));
        assert_eq!(held(&before, started.clone()), started);
        // What one left running shows and goes at once, and moves no row.
        let left = Row {
            left: "Running: Build".to_owned(),
            ..session("a", 1)
        };
        let before = list(vec![session("a", 2), session("b", 2)]);
        let shown = held(&before, list(vec![session("b", 2), left]));
        assert_eq!(said(&shown), own(&[("a", 1), ("b", 2)]));
        assert_eq!(shown[1].left, "Running: Build");
        assert_eq!(height(&shown), height(&before));
        let done = held(&shown, list(vec![session("b", 2), session("a", 1)]));
        assert_eq!(said(&done), own(&[("a", 1), ("b", 2)]));
        assert!(done[1].left.is_empty());
    }

    #[test]
    fn the_list_starts_a_session_then_lists_the_open_ones_and_what_can_be_opened() {
        let computer = [
            Entry::label("Studio"),
            Entry::item("far-session:k:s1", "Fix the build"),
        ];
        let listed = rows(
            Row::start("New session"),
            vec![Row::session(
                "t1",
                "Write the tests".to_owned(),
                "end-session:t1".to_owned(),
            )],
            computer
                .iter()
                .map(|entry| Row::of(entry, "codex"))
                .collect(),
        );
        let said: Vec<(Kind, &str)> = listed
            .iter()
            .map(|row| (row.kind, row.words.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                (Kind::Start, "New session"),
                (Kind::Session, "Write the tests"),
                (Kind::Heading, "Studio"),
                (Kind::Entry, "Fix the build"),
            ]
        );
        // Only an open session has a terminal file; the others run a menu entry.
        assert_eq!(listed[0].glyph, Some(Glyph::Plus));
        assert_eq!((listed[1].id.as_str(), listed[1].quiet), ("t1", false));
        assert_eq!(listed[1].ends, "end-session:t1");
        let far = &listed[3];
        assert_eq!(
            (far.entry.as_str(), far.ends.as_str()),
            ("far-session:k:s1", "")
        );
        assert_eq!((far.logo, far.quiet), ("codex", true));
        assert_eq!((top_of(&listed, 0), top_of(&listed, 2)), (6.0, 66.0));
        assert_eq!((height(&listed), height(&[])), (122.0, 0.0));
        // With nothing open the row that starts a session is still there.
        assert!(headed(vec![]).is_empty());
        assert_eq!(rows(Row::start("New session"), vec![], vec![]).len(), 1);
    }
}
