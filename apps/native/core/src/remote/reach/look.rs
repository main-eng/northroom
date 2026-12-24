//! How another computer's drive looks there and here (ADR-0032), which is the same: how its Home is
//! laid out, and its files' icons. That computer says so once its drive is looked at and each time
//! it changes, and is asked for the whole of what is changed here. The last change is what both
//! show.

use super::orders::token;
use crate::columns::{DriveLook, KeptDock, Widget};
use crate::remote::protocol::Ask;
use std::path::{Path, PathBuf};

/// The look it was asked to have.
struct Asked {
    token: String,
    look: DriveLook,
    /// The link it was asked on went before the answer came, or there was none to ask on.
    lost: bool,
}

impl Asked {
    fn ask(&self) -> Ask {
        Ask::DriveLook {
            token: self.token.clone(),
            look: self.look.clone(),
        }
    }
}

#[derive(Default)]
pub(super) struct Look {
    /// As that computer last said it is, its files by their paths there.
    told: Option<DriveLook>,
    /// The paths there of the widgets shown here: a file not known here yet has none.
    shown: Vec<PathBuf>,
    asked: Option<Asked>,
}

/// `home` with each file where `place` says it is. A widget whose file it can't place is left out.
fn placed(home: &KeptDock, place: impl Fn(&Path) -> Option<PathBuf>) -> KeptDock {
    let pages = home.pages.iter().filter_map(|widget| {
        Some(Widget {
            id: String::new(),
            path: place(&widget.path)?,
            cells: widget.cells,
            background: widget.background.clone(),
        })
    });
    KeptDock {
        pages: pages.collect(),
        ..*home
    }
}

impl Look {
    /// That computer says it looks so. Returns what was asked and lost, to be asked again; one
    /// that was changed there meanwhile stays as it is there.
    pub(super) fn told(&mut self, look: DriveLook) -> Option<Ask> {
        let same = self.told.as_ref() == Some(&look);
        self.told = Some(look);
        let asked = self.asked.as_mut().filter(|asked| asked.lost)?;
        if same {
            asked.lost = false;
            return Some(asked.ask());
        }
        self.asked = None;
        None
    }

    /// What was asked by `token` was done, or refused: what that computer said last holds. False
    /// when `token` is of no layout that is asked for.
    pub(super) fn answered(&mut self, token: &str) -> bool {
        let asked = self.asked.take_if(|asked| asked.token == token);
        asked.is_some()
    }

    pub(super) fn link_went(&mut self) {
        if let Some(asked) = &mut self.asked {
            asked.lost = true;
        }
    }

    /// As it is to be here, where `find` says a file there is. `None` while what was changed here
    /// is on its way, or before that computer said anything.
    pub(super) fn here(&mut self, find: impl Fn(&str) -> Option<PathBuf>) -> Option<DriveLook> {
        let told = self.told.as_ref().filter(|_| self.asked.is_none())?;
        let find = |path: &Path| find(path.to_str()?);
        let known = |widget: &&Widget| find(&widget.path).is_some();
        let shown = told.widgets.pages.iter().filter(known);
        self.shown = shown.map(|widget| widget.path.clone()).collect();
        Some(DriveLook {
            widgets: placed(&told.widgets, find),
            icons: told.icons.clone(),
        })
    }

    /// It was made to look so here, by `look`, whose files are where `there` says on that computer.
    /// Returns what to ask that computer, which is asked later while it is not `linked`. Before it
    /// said how its own is there is nothing to change: what it says then holds.
    pub(super) fn set(
        &mut self,
        look: &DriveLook,
        there: impl Fn(&Path) -> Option<String>,
        linked: bool,
    ) -> Option<Ask> {
        let told = self.told.as_ref()?;
        let mut widgets = placed(&look.widgets, |path| there(path).map(PathBuf::from));
        // One not shown here was not taken off here.
        let unseen = |widget: &&Widget| !self.shown.contains(&widget.path);
        widgets
            .pages
            .extend(told.widgets.pages.iter().filter(unseen).cloned());
        let asked = self.asked.insert(Asked {
            token: token(),
            look: DriveLook {
                widgets,
                icons: look.icons.clone(),
            },
            lost: !linked,
        });
        linked.then(|| asked.ask())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::widgets::{Background, Cells};

    fn home(paths: &[&str]) -> DriveLook {
        let widget = |(at, path): (usize, &&str)| Widget {
            id: String::new(),
            path: PathBuf::from(path),
            cells: Cells::new(u16::try_from(at).unwrap() * 12, 0, 12, 8),
            background: Background::Glass,
        };
        let widgets = KeptDock {
            hidden: false,
            space: Some(8),
            pages: paths.iter().enumerate().map(widget).collect(),
        };
        DriveLook {
            widgets,
            icons: serde_json::from_str(r#"{"items":{"A.html":"star"}}"#).unwrap(),
        }
    }

    /// A file there is here by the same name in `/here`, but for one that is not here yet.
    fn find(there: &str) -> Option<PathBuf> {
        let name = there.strip_prefix("/there/")?;
        (name != "Late.html").then(|| Path::new("/here").join(name))
    }

    fn there(here: &Path) -> Option<String> {
        let name = here.strip_prefix("/here").ok()?;
        Some(format!("/there/{}", name.display()))
    }

    fn asked(ask: Option<Ask>) -> (String, DriveLook) {
        match ask {
            Some(Ask::DriveLook { token, look }) => (token, look),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_drive_looks_as_the_last_change_on_either_computer_left_it() {
        let mut both = Look::default();
        assert_eq!(both.here(find), None);
        assert_eq!(both.set(&home(&["/here/A.html"]), there, true), None);

        assert_eq!(both.told(home(&["/there/A.html", "/there/B.html"])), None);
        let here = home(&["/here/A.html", "/here/B.html"]);
        assert_eq!(both.here(find), Some(here.clone()));

        // Changed here: what that computer says meanwhile is older than what it was asked.
        let (token, look) = asked(both.set(&home(&["/here/B.html"]), there, true));
        assert_eq!(look, home(&["/there/B.html"]));
        assert_eq!(both.told(home(&["/there/A.html", "/there/B.html"])), None);
        assert_eq!(both.here(find), None);
        both.told(home(&["/there/B.html"]));
        assert!(!both.answered("another"));
        assert_eq!(both.here(find), None);
        assert!(both.answered(&token));
        assert_eq!(both.here(find), Some(home(&["/here/B.html"])));

        // Changed there.
        both.told(home(&["/there/A.html", "/there/B.html"]));
        assert_eq!(both.here(find), Some(here));
    }

    #[test]
    fn a_widget_not_here_yet_stays_pinned_there() {
        let mut both = Look::default();
        both.told(home(&["/there/A.html", "/there/Late.html"]));
        assert_eq!(both.here(find), Some(home(&["/here/A.html"])));
        let (_, look) = asked(both.set(&DriveLook::default(), there, true));
        let left: Vec<_> = look
            .widgets
            .pages
            .iter()
            .map(|widget| &widget.path)
            .collect();
        assert_eq!(left, [Path::new("/there/Late.html")]);
    }

    #[test]
    fn what_was_changed_without_a_link_is_asked_once_there_is_one_unless_it_changed_there_too() {
        let was = home(&["/there/A.html"]);
        for (now, again) in [(was.clone(), true), (home(&["/there/B.html"]), false)] {
            let mut both = Look::default();
            both.told(was.clone());
            both.here(find);
            assert_eq!(both.set(&DriveLook::default(), there, false), None);
            assert_eq!(both.here(find), None);
            assert_eq!(both.told(now.clone()).is_some(), again);
            assert_eq!(both.here(find).is_none(), again);
        }
        // One asked for on a link that went is asked for again as well.
        let mut both = Look::default();
        both.told(was.clone());
        both.here(find);
        let (token, _) = asked(both.set(&DriveLook::default(), there, true));
        both.link_went();
        assert_eq!(asked(both.told(was)).0, token);
    }
}
