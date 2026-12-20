//! Web tabs (ADR-0028): a tab that shows a page from the web in place of a file or a session.
//! No file is one: its `Opened` holds the address and what the web view last said of the page
//! (`WebShown`), and the tabs file keeps the address for the next launch. A web location file
//! (`.webloc`, `.url`) shows its page the same way, as the file's view. Back and Forward walk
//! the page's own history before the tab's (`web_steps`), and what the person asks of the page
//! from the menu bar waits here for its view (`take_web_ask`).

use super::{Columns, EntryKind, Opened, Opening, Tab};

/// What a web page in a tab says of itself, as its web view last reported it.
#[derive(Clone, Debug, PartialEq)]
pub struct WebShown {
    /// The page's address; empty before one is typed in a new web tab.
    pub address: String,
    /// The page's own title; empty when it gives none.
    pub title: String,
    /// The web view can go back, or forward, through the pages it showed.
    pub back: bool,
    pub forward: bool,
    /// How close the page is drawn (`web::zoomed`); 1 as it is.
    pub zoom: f64,
}

impl WebShown {
    fn at(address: String) -> Self {
        Self {
            address,
            title: String::new(),
            back: false,
            forward: false,
            zoom: 1.0,
        }
    }
}

/// What the person asked of the page the active tab shows, which its view carries out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebAsk {
    Back,
    Forward,
    Reload,
    /// The address field takes the keys, with its address selected (Open Location…, ⌘L).
    Address,
    /// The find field opens over the page (⌘F).
    Find,
    /// The page is drawn a step closer (⌘=), or farther (⌘-).
    Closer,
    Farther,
}

/// The id of the web tab opened `number`th: no file's or session's id has a colon after `web`.
fn web_id(number: u64) -> String {
    format!("web:{number}")
}

/// Whether the web page `tab` shows can go `ask` (Back or Forward) in its own history.
pub(super) fn can_step(tab: &Tab, ask: WebAsk) -> bool {
    tab.opened
        .as_ref()
        .and_then(|opened| opened.web.as_ref())
        .is_some_and(|web| match ask {
            WebAsk::Back => web.back,
            WebAsk::Forward => web.forward,
            _ => false,
        })
}

/// The address a web tab keeps for the next launch and for Reopen Closed Tab: a web tab's,
/// once it has one.
pub(super) fn kept_address(opened: &Opened) -> Option<String> {
    (opened.kind == EntryKind::Web)
        .then(|| opened.web.as_ref().map(|web| web.address.clone()))
        .flatten()
        .filter(|address| !address.is_empty())
}

impl Columns {
    /// A web tab not opened before, showing `address` (empty: none typed yet).
    pub(super) fn web_tab(&mut self, address: String) -> Opened {
        self.webs_opened += 1;
        let language = crate::ffi::interface_language();
        let untitled = crate::strings::text(language, crate::strings::key::WEB_UNTITLED);
        Opened {
            id: web_id(self.webs_opened),
            kind: EntryKind::Web,
            title: crate::web::title("", &address, untitled),
            together: Vec::new(),
            starts_playing: false,
            scroll: 0.0,
            web: Some(WebShown::at(address)),
        }
    }

    /// Opens `address` (`None`: a new web tab with none typed yet) in a web tab: the active tab
    /// when it shows nothing, else a new one beside it, which is the one in use (`Front`) or
    /// waits behind it (`Behind`), as a link ⌘-pressed in a browser does. Returns its id.
    pub fn open_web(&mut self, address: Option<&str>, place: Opening) -> String {
        let opened = self.web_tab(address.unwrap_or_default().to_owned());
        let id = opened.id.clone();
        let empty = self.tab().opened.is_none() && !self.tab().settings;
        if empty {
            self.show_opened(opened);
            return id;
        }
        let mut tab = self.new_tab();
        tab.opened = Some(opened);
        self.tabs.insert(self.active + 1, tab);
        match place {
            Opening::Front => self.active += 1,
            Opening::Behind => self.tabs[self.active + 1].unseen = true,
        }
        self.revision += 1;
        self.choose_opened();
        id
    }

    /// Open Location… (⌘L): the address field of the web page the active tab shows takes the
    /// keys; a tab that shows nothing becomes a web tab with none typed yet, and from any
    /// other tab a new web tab opens beside it.
    pub fn open_location(&mut self) {
        if self.web_shown().is_none() {
            self.open_web(None, Opening::Front);
        }
        self.ask_web(WebAsk::Address);
    }

    /// The web page the active tab shows, by its id, with what it says of itself: a web tab's,
    /// or a web location file's once its view has reported (`web_reported`).
    pub fn web_shown(&self) -> Option<(&str, &WebShown)> {
        let opened = self.tab().opened.as_ref()?;
        Some((opened.id.as_str(), opened.web.as_ref()?))
    }

    /// Asks the page the active tab shows to carry out `ask`. False when it shows none.
    pub fn ask_web(&mut self, ask: WebAsk) -> bool {
        let Some(id) = self.web_shown().map(|(id, _)| id.to_owned()) else {
            return false;
        };
        self.web_asked = Some((id, ask));
        self.revision += 1;
        true
    }

    /// What was asked of the page whose id is `id` and not yet carried out, taken once.
    pub fn take_web_ask(&mut self, id: &str) -> Option<WebAsk> {
        match self.web_asked.take() {
            Some((asked, ask)) if asked == id => Some(ask),
            other => {
                self.web_asked = other;
                None
            }
        }
    }

    /// Back or Forward in the page the active tab shows, when its own history goes that way.
    pub(super) fn web_steps(&mut self, ask: WebAsk) -> bool {
        can_step(self.tab(), ask) && self.ask_web(ask)
    }

    /// The ids of every web page the tabs show, in every space: a web tab's, or a web location
    /// file's. A view kept for one whose id is not among them can go.
    pub fn web_ids(&self) -> Vec<String> {
        let away = self.away.values().flat_map(|(tabs, _)| tabs.iter());
        self.tabs
            .iter()
            .chain(away)
            .filter_map(|tab| tab.opened.as_ref())
            .filter(|opened| {
                opened.kind == EntryKind::Web || crate::web::is_location(&opened.title)
            })
            .map(|opened| opened.id.clone())
            .collect()
    }

    /// The web view of the page whose id is `id` says it shows `address`, titled `title`, and
    /// whether it can go back and forward. A web tab takes the page's title for its name; a
    /// web location file keeps its own. The window redraws only when the tab's name, its
    /// address or Back and Forward change.
    pub fn web_reported(
        &mut self,
        id: &str,
        address: &str,
        title: &str,
        back: bool,
        forward: bool,
    ) {
        let language = crate::ffi::interface_language();
        let untitled = crate::strings::text(language, crate::strings::key::WEB_UNTITLED);
        let mut changed = false;
        for opened in self.opened_all_mut().filter(|opened| opened.id == id) {
            let web = opened
                .web
                .get_or_insert_with(|| WebShown::at(String::new()));
            let now = WebShown {
                address: address.to_owned(),
                title: title.to_owned(),
                back,
                forward,
                zoom: web.zoom,
            };
            changed |= *web != now;
            *web = now;
            if opened.kind == EntryKind::Web {
                opened.title = crate::web::title(title, address, untitled);
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    /// The page whose id is `id` is drawn at `zoom`, kept with its tab for when it shows again.
    pub fn web_zoomed(&mut self, id: &str, zoom: f64) {
        for opened in self.opened_all_mut().filter(|opened| opened.id == id) {
            if let Some(web) = opened.web.as_mut() {
                web.zoom = zoom;
            }
        }
    }

    /// What every tab shows, in every space.
    fn opened_all_mut(&mut self) -> impl Iterator<Item = &mut Opened> {
        let away = self.away.values_mut().flat_map(|(tabs, _)| tabs.iter_mut());
        self.tabs
            .iter_mut()
            .chain(away)
            .filter_map(|tab| tab.opened.as_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;

    fn columns() -> (tempfile::TempDir, tempfile::TempDir, Columns) {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        std::fs::write(root.path().join("AGENTS.md"), b"x").expect("page");
        let workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        (root, metadata, Columns::open(workspace).expect("columns"))
    }

    #[test]
    fn a_web_tab_opens_beside_the_tab_in_use_and_back_walks_its_page_first() {
        let (_root, _metadata, mut columns) = columns();
        let first = columns.open_web(Some("https://example.com/"), Opening::Front);
        assert_eq!(
            columns.tab_count(),
            1,
            "a tab that shows nothing becomes the web tab"
        );
        assert_eq!(columns.tab_title(0), "example.com");
        let second = columns.open_web(Some("https://docs.rs/"), Opening::Front);
        assert_ne!(first, second);
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, 1));
        assert!(
            !columns.can_go_back(),
            "a new web tab has nothing to go back to"
        );
        columns.web_reported(
            &second,
            "https://docs.rs/serde",
            "serde - Rust",
            true,
            false,
        );
        assert_eq!(columns.tab_title(1), "serde - Rust");
        assert_eq!(columns.tab_glyph(1), crate::glyph::Glyph::Globe);
        assert!(columns.can_go_back() && !columns.can_go_forward());
        columns.go_back();
        assert_eq!(
            columns.active_tab(),
            1,
            "Back stays in the tab, in its page"
        );
        assert_eq!(
            columns.take_web_ask(&first),
            None,
            "only the page in use is asked"
        );
        assert_eq!(columns.take_web_ask(&second), Some(WebAsk::Back));
        assert_eq!(
            columns.take_web_ask(&second),
            None,
            "an ask is carried out once"
        );
        columns.open_web(Some("https://example.org/"), Opening::Behind);
        assert_eq!(
            columns.active_tab(),
            1,
            "a link ⌘-pressed in a page waits behind it"
        );
        assert!(columns.tab_unseen(2));
        assert_eq!(columns.web_ids().len(), 3);
    }

    #[test]
    fn a_web_tab_stays_when_the_drive_is_listed_again() {
        let (_root, _metadata, mut columns) = columns();
        columns.open_web(Some("https://example.com/"), Opening::Front);
        columns.refresh().expect("listed again");
        assert!(
            columns.web_shown().is_some(),
            "a web page is no file of the drive that could have gone"
        );
    }

    #[test]
    fn open_location_asks_the_page_in_use_else_opens_a_web_tab() {
        let (_root, _metadata, mut columns) = columns();
        columns.open_location();
        let (id, web) = columns
            .web_shown()
            .map(|(id, web)| (id.to_owned(), web.clone()))
            .expect("web");
        assert_eq!(web.address, "", "nothing typed yet");
        assert_eq!(columns.tab_count(), 1);
        assert_eq!(columns.take_web_ask(&id), Some(WebAsk::Address));
        columns.open_location();
        assert_eq!(
            columns.tab_count(),
            1,
            "the address field of the page in use takes the keys"
        );
        assert_eq!(columns.take_web_ask(&id), Some(WebAsk::Address));
    }

    #[test]
    fn a_web_tab_comes_back_at_the_next_launch_and_reopens_once_closed() {
        let (root, metadata, mut columns) = columns();
        let id = columns.open_web(Some("https://example.com/"), Opening::Front);
        columns.web_reported(&id, "https://example.com/news", "News", false, false);
        columns.web_zoomed(&id, 1.25);
        columns.keep_tabs();
        let workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        let again = Columns::open(workspace).expect("columns");
        if TABS {
            assert_eq!(again.tab_count(), 1);
            let (_, web) = again.web_shown().expect("the web tab");
            assert_eq!(web.address, "https://example.com/news");
            assert_eq!(
                again.tab_title(0),
                "example.com",
                "named again once its page reports"
            );
        } else {
            assert!(
                again.web_shown().is_none(),
                "no web tabs where none are shown"
            );
        }
        let back = columns.open_web(Some("https://docs.rs/"), Opening::Front);
        let at = columns.active_tab();
        columns.close_tab(at);
        assert!(!columns.web_ids().contains(&back));
        columns.reopen_closed_tab();
        let (_, web) = columns.web_shown().expect("reopened");
        assert_eq!(web.address, "https://docs.rs/");
    }

    use crate::web::TABS;
}
