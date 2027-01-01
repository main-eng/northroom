//! The tabs of a drive, which are the same on every computer that shows it (ADR-0039). The
//! computer whose drive it is keeps the row. Another that shows the drive has a row of its own to
//! draw at once and to change with no link, and the two are brought together by what each changed
//! since they last agreed (`merge`), so a page an agent opens there is never lost to a tab closed
//! here at the same moment.
//!
//! Which tab is in use and how far each is scrolled is each computer's own, and so are Settings
//! and web tabs, which not every system has (`web::TABS`).

use super::{Columns, Opened, Tab};
use crate::terminal::launch::Elsewhere;
use crate::workspace::EntryKind;
use std::path::{Path, PathBuf};

/// What a shared tab shows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shows {
    File(PathBuf),
    /// A session, by its id.
    Session(String),
}

/// One tab of the row.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SharedTab {
    #[serde(flatten)]
    pub shows: Shows,
    /// When it was last opened, in milliseconds since 1970 by the clock of the computer whose drive
    /// it is, and by no other: 0 until that computer has it.
    #[serde(default)]
    pub opened: u64,
    /// A program or an agent opened it, and the person has not been to it since on any computer.
    #[serde(default)]
    pub waits: bool,
}

/// The tabs of a row another computer sent or an earlier run kept, without those that show what this
/// version does not know.
pub fn read_tabs<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<SharedTab>, D::Error> {
    let tabs: Vec<serde_json::Value> = serde::Deserialize::deserialize(from)?;
    let known = tabs.into_iter().map(serde_json::from_value);
    Ok(known.filter_map(Result::ok).collect())
}

/// What the computer whose drive it is said of its tabs, all as they are named here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabsTold {
    /// The row here that it was asked to take and has answered since.
    pub answered: Option<Vec<SharedTab>>,
    pub tabs: Vec<SharedTab>,
}

/// What was last kept of the tabs: what each shows by its id, when it was last opened and whether it
/// waits, and the row both computers had.
pub(super) type TabsKept = (Vec<(Option<String>, u64, bool)>, Vec<SharedTab>);

/// The tab of `row` that shows what `tab` does.
fn same<'a>(row: &'a [SharedTab], tab: &SharedTab) -> Option<&'a SharedTab> {
    row.iter().find(|one| one.shows == tab.shows)
}

/// The row `theirs` with what was done to the row `was` to make it `now`: tabs closed, opened, moved
/// and looked at. One closed stays when it was opened there again since.
pub fn merge(was: &[SharedTab], now: &[SharedTab], theirs: &[SharedTab]) -> Vec<SharedTab> {
    let opened_since =
        |tab: &SharedTab| same(was, tab).is_none_or(|before| tab.opened > before.opened);
    let mut row: Vec<SharedTab> = theirs
        .iter()
        .filter(|tab| same(now, tab).is_some() || opened_since(tab))
        .map(|tab| marked(tab, same(now, tab)))
        .collect();
    for (at, tab) in now.iter().enumerate() {
        if !opened_since(tab) || same(&row, tab).is_some() {
            continue;
        }
        let mut left = now[..at].iter().rev();
        let beside = left.find_map(|left| row.iter().position(|one| one.shows == left.shows));
        row.insert(beside.map_or(0, |left| left + 1), tab.clone());
    }
    let order = |of: &[SharedTab], and: &[SharedTab]| -> Vec<Shows> {
        let both = of.iter().filter(|tab| same(and, tab).is_some());
        both.map(|tab| tab.shows.clone()).collect()
    };
    if order(was, now) != order(now, was) {
        let moved: Vec<SharedTab> = now
            .iter()
            .filter_map(|tab| same(&row, tab).cloned())
            .collect();
        let places = row.iter_mut().filter(|tab| same(now, tab).is_some());
        for (place, tab) in places.zip(moved) {
            *place = tab;
        }
    }
    row
}

/// `theirs` once the person has been to it on either computer since it was last opened.
fn marked(theirs: &SharedTab, mine: Option<&SharedTab>) -> SharedTab {
    let Some(mine) = mine.filter(|mine| mine.opened >= theirs.opened) else {
        return theirs.clone();
    };
    SharedTab {
        waits: mine.waits && (theirs.waits || mine.opened > theirs.opened),
        ..mine.clone()
    }
}

impl Columns {
    /// When a tab is opened now that last was at `last`. Another computer's drive has that
    /// computer's word for it.
    pub(super) fn opened_now(&self, last: u64) -> u64 {
        if self.computer.is_some() {
            return last;
        }
        let since = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        let now = u64::try_from(since.as_millis()).unwrap_or(u64::MAX);
        now.max(last.saturating_add(1))
    }

    /// The person was looking at the tab in use until now, and at what was opened in it again
    /// meanwhile.
    pub(super) fn saw_tab_in_use(&mut self) {
        if let Some(tab) = self.active_tab().and_then(|at| self.tabs.get_mut(at)) {
            tab.unseen = false;
        }
    }

    /// What each tab shows that can be shared. A second tab that shows the same is this window's own.
    fn tabs_show(&self) -> Vec<Option<Shows>> {
        let mut all: Vec<Option<Shows>> = Vec::with_capacity(self.tabs.len());
        for at in 0..self.tabs.len() {
            let shows = self.tab_shows(at).filter(|shows| {
                let mut before = all.iter().flatten();
                before.all(|one| one != shows)
            });
            all.push(shows);
        }
        all
    }

    /// What tab `at` shows, by the tab alone: whether its file is there just now is not asked, or a
    /// file written anew at that instant would be taken for a tab the person closed.
    fn tab_shows(&self, at: usize) -> Option<Shows> {
        let opened = self.tabs.get(at)?.opened.as_ref()?;
        match opened.kind {
            EntryKind::Web => None,
            EntryKind::Terminal => Some(Shows::Session(opened.id.clone())),
            _ => {
                let path = self.workspace.listed_path(&opened.id)?;
                Some(Shows::File(path.to_owned()))
            }
        }
    }

    /// Lets go of what tab `at` shows, which is gone. Nobody closed the tab: a file may only be away
    /// while it is written anew, and when it has gone there as well, that computer closes its tab
    /// itself.
    pub(super) fn forget_gone(&mut self, at: usize) {
        let gone = self.tab_shows(at);
        self.was_not_closed(gone.as_ref());
        self.tabs[at].opened = None;
    }

    /// A tab that showed `gone` is not in the row any more, and the person did not close it.
    pub(super) fn was_not_closed(&mut self, gone: Option<&Shows>) {
        self.tabs_agreed.retain(|tab| Some(&tab.shows) != gone);
    }

    /// The session `id` is not on the computer whose drive this is any more: it ends here too, with
    /// its tabs, which nobody closed. That computer closes its own when the session ended there. One
    /// that quits lists none for a while, and has its sessions and their tabs again when it is back.
    pub(crate) fn session_ended_there(&mut self, id: &str) {
        self.was_not_closed(Some(&Shows::Session(id.to_owned())));
        self.end_session(id);
    }

    /// Something was done to the tabs here: the computer whose drive it is is told, and they are
    /// kept.
    pub(crate) fn tabs_changed(&mut self) {
        self.say_tabs();
        self.keep_changed_tabs();
    }

    /// Keeps the tabs for the next launch when the row is not as it was last kept. It is not left
    /// for the quit, which a crash or the system's own restart has none of: a row from long before
    /// would then close on the other computer what was opened since.
    pub(super) fn keep_changed_tabs(&mut self) {
        if self.tabs_kept != self.tabs_to_keep() {
            self.keep_tabs();
        }
    }

    /// What of the tabs is kept as soon as it changes.
    pub(super) fn tabs_to_keep(&self) -> TabsKept {
        let id = |tab: &Tab| tab.opened.as_ref().map(|opened| opened.id.clone());
        let tabs = self.tabs.iter();
        let tabs = tabs.map(|tab| (id(tab), tab.opened_at, tab.unseen));
        (tabs.collect(), self.tabs_agreed.clone())
    }

    /// The tabs that are shared, in their order: those both computers had, and those that show what
    /// the computer whose drive it is has as well by now, which `is_there` tells. That it has one
    /// of the first is not asked: for a moment it may not seem so, while its file is written anew,
    /// and the tab would be taken for closed.
    fn shared_tabs(&self, is_there: impl Fn(&Shows) -> bool) -> Vec<SharedTab> {
        let shown = self.tabs_show();
        let agreed = &self.tabs_agreed;
        let is_there =
            |shows: &Shows| agreed.iter().any(|tab| tab.shows == *shows) || is_there(shows);
        let tabs = shown.into_iter().zip(&self.tabs);
        tabs.filter_map(|(shows, tab)| {
            Some(SharedTab {
                shows: shows.filter(is_there)?,
                opened: tab.opened_at,
                waits: tab.unseen,
            })
        })
        .collect()
    }

    /// The tabs of this computer's drive, for the computers that show it. They are told several
    /// times a second, so this is worked out only once something changed.
    pub(crate) fn tabs_to_tell(&mut self) -> Vec<SharedTab> {
        match &self.tabs_told {
            Some((at, tabs)) if *at == self.revision => tabs.clone(),
            _ => {
                let tabs = self.shared_tabs(|_| true);
                self.tabs_told = Some((self.revision, tabs.clone()));
                tabs
            }
        }
    }

    /// A computer that shows this drive had the row `was` and has made it `now`: the same is done to
    /// the row here, and kept at once, since that computer takes it as done.
    pub(crate) fn take_tabs(&mut self, was: Vec<SharedTab>, now: Vec<SharedTab>) {
        let (was, now) = (self.found_here(was), self.found_here(now));
        let mine = self.shared_tabs(|_| true);
        let row = merge(&was, &now, &mine);
        self.lay_tabs(&mine, &row);
        self.keep_changed_tabs();
    }

    /// `tabs` with each file by the path it has here. One that is not here is left out.
    fn found_here(&mut self, tabs: Vec<SharedTab>) -> Vec<SharedTab> {
        let found = tabs.into_iter().filter_map(|tab| {
            let shows = match tab.shows {
                Shows::File(path) => {
                    let id = self.workspace.id_listed_at(&path).ok()?;
                    Shows::File(self.workspace.path_of(&id).ok()?)
                }
                session => session,
            };
            Some(SharedTab { shows, ..tab })
        });
        found.collect()
    }

    /// Brings the tabs of another computer's drive in step with what it says of them, and asks it
    /// for what was done to them here.
    pub(super) fn follow_tabs(&mut self) {
        let Some(key) = self.computer.clone() else {
            return;
        };
        if let Some(told) = crate::remote::app::tabs(&key) {
            self.meet_tabs(told, |shows| is_there(&key, shows));
        }
        self.say_tabs();
    }

    /// Asks the computer whose drive this is for what was done to its tabs here, if anything was.
    pub(crate) fn say_tabs(&mut self) {
        let Some(key) = self.computer.clone() else {
            return;
        };
        if let Some((was, now)) = self.tabs_to_ask(|shows| is_there(&key, shows)) {
            crate::remote::app::set_tabs(&key, was, now);
        }
    }

    /// The row both computers last had and the one here now, when they differ.
    pub(crate) fn tabs_to_ask(
        &self,
        is_there: impl Fn(&Shows) -> bool,
    ) -> Option<(Vec<SharedTab>, Vec<SharedTab>)> {
        let now = self.shared_tabs(is_there);
        (now != self.tabs_agreed).then(|| (self.tabs_agreed.clone(), now))
    }

    /// The tabs here become those the other computer `told` of, with what was done here since both
    /// were the same.
    pub(crate) fn meet_tabs(&mut self, told: TabsTold, is_there: impl Fn(&Shows) -> bool) {
        let theirs = told.tabs;
        if let Some(answered) = told.answered {
            let taken = |tab: SharedTab| match same(&theirs, &tab) {
                // It was opened there by this asking, and not again since.
                Some(taken) if tab.opened == 0 => Some(SharedTab {
                    opened: taken.opened,
                    ..tab
                }),
                Some(_) => Some(tab),
                // One that computer did not take, which it may not be able to show, was not closed
                // there: it stays this window's own.
                None => same(&self.tabs_agreed, &tab).is_some().then_some(tab),
            };
            self.tabs_agreed = answered.into_iter().filter_map(taken).collect();
        }
        let mine = self.shared_tabs(is_there);
        let row = merge(&self.tabs_agreed, &mine, &theirs);
        self.lay_tabs(&mine, &row);
        // Nor was one closed here that can't be shown here.
        let shown = self.tabs_show();
        let is_missing = |tab: &SharedTab| {
            same(&row, tab).is_some() && !shown.iter().flatten().any(|one| *one == tab.shows)
        };
        self.tabs_agreed = theirs;
        self.tabs_agreed.retain(|tab| !is_missing(tab));
        self.keep_changed_tabs();
    }

    /// Makes the shared tabs, which are `before`, the `row`. The tab in use stays in use, unless it
    /// is closed.
    fn lay_tabs(&mut self, before: &[SharedTab], row: &[SharedTab]) {
        if before == row {
            return;
        }
        let closed = before.iter().filter(|tab| same(row, tab).is_none());
        let closed: Vec<&Shows> = closed.map(|tab| &tab.shows).collect();
        for at in (0..self.tabs.len()).rev() {
            // Any other tab that shows the same goes too, or it would be taken for this one. Reopen
            // Closed Tab is for what was closed in this window: each file looked at in one tab on
            // the other computer closes the one before it here.
            if self
                .tab_shows(at)
                .is_some_and(|shows| closed.contains(&&shows))
            {
                self.take_tab_out(at);
            }
        }
        let mut shown = self.tabs_show();
        for (at, tab) in row.iter().enumerate() {
            if shown.iter().flatten().any(|one| *one == tab.shows) {
                continue;
            }
            let Some(opened) = self.opened_as(&tab.shows) else {
                continue;
            };
            let place = |left: &SharedTab| {
                shown
                    .iter()
                    .position(|one| one.as_ref() == Some(&left.shows))
            };
            let beside = row[..at].iter().rev().find_map(place);
            let at = beside.map_or(0, |left| left + 1);
            self.add_waiting(at, opened);
            shown.insert(at, Some(tab.shows.clone()));
        }
        self.order_tabs(shown, row);
        self.revision += 1;
    }

    /// Puts the tabs that show what `row` does in its order, in the places they have among the
    /// others, and marks them as it does. `shown` is what each tab shows.
    fn order_tabs(&mut self, mut shown: Vec<Option<Shows>>, row: &[SharedTab]) {
        let in_use = self.tabs.get(self.active).map(|tab| tab.id);
        let of_row = |shows: &Option<Shows>| {
            let shows = shows.as_ref()?;
            row.iter().find(|tab| tab.shows == *shows)
        };
        let places: Vec<usize> = (0..shown.len())
            .filter(|at| of_row(&shown[*at]).is_some())
            .collect();
        let tabs = row
            .iter()
            .filter(|tab| shown.contains(&Some(tab.shows.clone())));
        let tabs: Vec<&SharedTab> = tabs.collect();
        for (place, shared) in places.into_iter().zip(tabs) {
            let from = shown
                .iter()
                .position(|one| one.as_ref() == Some(&shared.shows));
            let from = from.unwrap_or(place);
            self.tabs.swap(place, from);
            shown.swap(place, from);
            let tab = &mut self.tabs[place];
            // One opened on another computer first is this drive's from now on.
            let is_new = shared.opened == 0;
            tab.opened_at = if is_new { tab.opened_at } else { shared.opened };
            tab.unseen = shared.waits;
        }
        let now = self.tabs.iter().position(|tab| Some(tab.id) == in_use);
        self.active = now.unwrap_or(self.active);
    }

    /// Puts a tab that shows `opened` at `at` in the row. The one in use stays in use.
    fn add_waiting(&mut self, at: usize, opened: Opened) {
        let tab = Tab {
            opened: Some(opened),
            ..self.new_tab()
        };
        if at <= self.active && !self.tabs.is_empty() {
            self.active += 1;
        }
        self.tabs.insert(at, tab);
    }

    /// `shows` as a tab shows it; `None` when it is not here or the window can't show it. What the
    /// other computer has in a tab it can show, so its file is not fetched to find out.
    fn opened_as(&mut self, shows: &Shows) -> Option<Opened> {
        match shows {
            Shows::File(path) => {
                let id = self.workspace.id_listed_at(path).ok()?;
                let opened = self.opened_of(&id)?;
                let is_own = self.computer.is_none();
                let goes_on = is_own && self.opens_elsewhere(opened.kind, &id).is_some();
                (!goes_on).then_some(opened)
            }
            Shows::Session(id) => {
                if self.sessions.get(id).is_none() {
                    let far = Elsewhere::of(id)?;
                    let title = crate::remote::app::session(&far)?.name;
                    self.list_far_session(&far, &title);
                }
                self.session_opened(id)
            }
        }
    }
}

/// Whether the computer with `key` has what `shows` names here. A file made here a moment ago is
/// still on its way there.
fn is_there(key: &str, shows: &Shows) -> bool {
    match shows {
        Shows::File(path) => crate::remote::app::is_there(key, path),
        Shows::Session(_) => true,
    }
}

impl SharedTab {
    /// The tab with its file where `place` says it is. `None` when it says nowhere.
    pub fn placed(self, place: impl FnOnce(&Path) -> Option<PathBuf>) -> Option<Self> {
        let shows = match self.shows {
            Shows::File(path) => Shows::File(place(&path)?),
            session => session,
        };
        Some(Self { shows, ..self })
    }
}

#[cfg(test)]
mod tests;
