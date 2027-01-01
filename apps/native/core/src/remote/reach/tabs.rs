//! The tabs of another computer's drive, which are the same there and here (`columns::shared`). That
//! computer says what they are once its drive is looked at and each time they change, and is asked
//! for what was done to them here: the row as both last had it and the one here now, so what was
//! done there meanwhile stays. What was asked on a link that went is worked out anew on the next,
//! from what that computer then says.

use super::orders::token;
use crate::columns::{SharedTab, Shows, TabsTold};
use crate::remote::protocol::Ask;
use crate::terminal::launch::Elsewhere;
use std::path::{Path, PathBuf};

type Row = Vec<SharedTab>;

#[derive(Default)]
pub(super) struct Tabs {
    /// As that computer last said they are, named as they are there.
    told: Option<Row>,
    /// The row it is asked to take, by this token, named as it is here.
    asked: Option<(String, Row)>,
    answered: Option<Row>,
    /// What it was asked last, which it is not asked again while it says the same of its tabs: it
    /// did not take all of it.
    last: Option<(Row, Row)>,
}

/// `row` with each file where `place` says it is, and each session by the name `call` gives it. One
/// that neither knows is left out.
fn placed(
    row: &[SharedTab],
    place: impl Fn(&Path) -> Option<PathBuf>,
    call: impl Fn(&str) -> Option<String>,
) -> Row {
    let tabs = row.iter().filter_map(|tab| {
        let shows = match &tab.shows {
            Shows::File(path) => Shows::File(place(path)?),
            Shows::Session(id) => Shows::Session(call(id)?),
        };
        Some(SharedTab { shows, ..*tab })
    });
    tabs.collect()
}

impl Tabs {
    pub(super) fn told(&mut self, tabs: Row) {
        if self.told.as_ref() != Some(&tabs) {
            self.last = None;
        }
        self.told = Some(tabs);
    }

    /// Whether that computer said what its tabs are, over this link.
    pub(super) fn are_told(&self) -> bool {
        self.told.is_some()
    }

    /// What was asked by `token` was done. False when `token` is of nothing that is asked for.
    pub(super) fn answered(&mut self, token: &str) -> bool {
        let asked = self.asked.take_if(|(asked, _)| asked == token);
        let is_its = asked.is_some();
        self.answered = asked.map(|(_, row)| row).or(self.answered.take());
        is_its
    }

    /// What was said on it is old by the next.
    pub(super) fn link_went(&mut self) {
        *self = Self::default();
    }

    /// What is to be known of them here, where `find` says a file there is and `call` what a session
    /// there is called. `None` while what was done here is on its way, or before that computer said
    /// anything.
    pub(super) fn here(
        &mut self,
        find: impl Fn(&str) -> Option<PathBuf>,
        call: impl Fn(&str) -> Option<String>,
    ) -> Option<TabsTold> {
        let told = self.told.as_ref().filter(|_| self.asked.is_none())?;
        Some(TabsTold {
            tabs: placed(told, |path| find(path.to_str()?), call),
            answered: self.answered.take(),
        })
    }

    /// The row both had, `was`, is `now` here, its files where `there` says on that computer. Returns
    /// what to ask, which is nothing until that computer said what its tabs are, and while it has
    /// yet to answer.
    pub(super) fn set(
        &mut self,
        was: Row,
        now: Row,
        there: impl Fn(&Path) -> Option<String>,
    ) -> Option<Ask> {
        if self.told.is_none() || self.asked.is_some() {
            return None;
        }
        let both = (was, now);
        if self.last.as_ref() == Some(&both) {
            return None;
        }
        let named = |row: &[SharedTab]| {
            let place = |path: &Path| there(path).map(PathBuf::from);
            placed(row, place, |id| Elsewhere::of(id).map(|far| far.session))
        };
        let token = token();
        let ask = Ask::Tabs {
            token: token.clone(),
            was: named(&both.0),
            now: named(&both.1),
        };
        self.asked = Some((token, both.1.clone()));
        self.last = Some(both);
        Some(ask)
    }
}
