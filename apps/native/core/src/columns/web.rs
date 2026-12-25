//! Web tabs (ADR-0028): a tab that shows a page from the web in place of a file or a session.
//! No file is one: its `Opened` holds the address and what the web view last said of the page
//! (`WebShown`), and the tabs file keeps the address for the next launch. A web location file
//! (`.webloc`, `.url`) shows its page the same way, as the file's view. Back and Forward walk
//! the page's own history before the tab's (`web_steps`), and what the person asks of the page
//! from the menu bar waits here for its view (`take_web_ask`).

use super::{Columns, EntryKind, Opened, Opening, Tab};
use crate::window::text_size::Step;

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
    /// The page stops loading.
    Stop,
    /// The address field takes the keys, with its address selected (Open Location…, ⌘L).
    Address,
    /// The find field opens over the page (⌘F).
    Find,
    /// The page is drawn a step larger (⌘+) or smaller (⌘-), or at its own size (⌘0).
    Zoom(Step),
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
        let language = crate::ffi::interface_language();
        let untitled = crate::strings::text(language, crate::strings::key::WEB_UNTITLED);
        Opened {
            id: web_id(super::next_opened()),
            kind: EntryKind::Web,
            title: crate::web::title("", &address, untitled),
            together: Vec::new(),
            starts_playing: false,
            scroll: 0.0,
            web: Some(WebShown::at(address)),
        }
    }

    /// Opens `address` (`None`: a new web tab with none typed yet) in a web tab beside the
    /// active one, which is the one in use (`Front`, and always from Home) or waits behind it
    /// (`Behind`), as a link ⌘-pressed in a browser does. Returns its id.
    pub fn open_web(&mut self, address: Option<&str>, place: Opening) -> String {
        let opened = self.web_tab(address.unwrap_or_default().to_owned());
        let id = opened.id.clone();
        if self.at_home {
            self.show_opened(opened);
            return id;
        }
        match place {
            Opening::Front => {
                let mut tab = self.new_tab();
                tab.opened = Some(opened);
                self.add_tab(tab);
            }
            Opening::Behind => self.wait_beside(opened),
        }
        self.choose_opened();
        id
    }

    /// Opens `address` for another program (a link pressed in Mail, `open https://…`) in a web tab
    /// of its own, as `open_from_outside` does a file: one that waits (`Behind`) leaves Home, or
    /// the tab in use, and what is selected in the tree as they were.
    pub fn open_web_from_outside(&mut self, address: &str, opening: Opening) {
        match opening {
            Opening::Front => {
                self.open_web(Some(address), opening);
            }
            Opening::Behind => {
                let opened = self.web_tab(address.to_owned());
                self.wait_beside(opened);
            }
        }
    }

    /// Shows the page at `address` that waits in its tab, the last of them opened.
    pub fn show_waiting_page(&mut self, address: &str) {
        let waits = |tab: &Tab| {
            let web = tab.opened.as_ref().and_then(|opened| opened.web.as_ref());
            tab.unseen && web.is_some_and(|web| web.address == address)
        };
        // Each opens beside the tab in use, so the last is the first of them.
        if let Some(index) = self.tabs.iter().position(waits) {
            self.select_tab(index);
        }
    }

    /// Puts `opened` in a new tab beside the one in use, marked as not yet seen.
    fn wait_beside(&mut self, opened: Opened) {
        let mut tab = self.new_tab();
        tab.opened = Some(opened);
        tab.unseen = true;
        self.tabs.insert(self.beside(), tab);
        self.revision += 1;
    }

    /// Open Location… (⌘L): the address field of the web page the active tab shows takes the
    /// keys; from Home and any other tab a new web tab opens, with none typed yet.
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

    /// The ids of every web page the tabs show: a web tab's, or a web location file's. A view
    /// kept for one whose id is not among them can go.
    pub fn web_ids(&self) -> Vec<String> {
        self.tabs
            .iter()
            .filter_map(|tab| tab.opened.as_ref())
            .filter(|opened| {
                opened.kind == EntryKind::Web || crate::web::is_location(&opened.title)
            })
            .map(|opened| opened.id.clone())
            .collect()
    }

    /// The web view of the page whose id is `id` says it shows `address`, titled `title`, and
    /// whether it can go back and forward. A web tab takes the page's title for its name; a
    /// web location file keeps its own. Returns whether the tab's name, its address or Back
    /// and Forward changed, which is all the window draws again for.
    pub fn web_reported(
        &mut self,
        id: &str,
        address: &str,
        title: &str,
        back: bool,
        forward: bool,
    ) -> bool {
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
        changed
    }

    /// The page whose id is `id` is drawn at `zoom`, kept with its tab for when it shows again.
    pub fn web_zoomed(&mut self, id: &str, zoom: f64) {
        for opened in self.opened_all_mut().filter(|opened| opened.id == id) {
            if let Some(web) = opened.web.as_mut() {
                web.zoom = zoom;
            }
        }
    }

    /// What every tab shows.
    fn opened_all_mut(&mut self) -> impl Iterator<Item = &mut Opened> {
        self.tabs.iter_mut().filter_map(|tab| tab.opened.as_mut())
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
        assert_eq!(columns.tab_count(), 1, "from Home it is the only tab");
        assert_eq!(columns.tab_title(0), "example.com");
        let second = columns.open_web(Some("https://docs.rs/"), Opening::Front);
        assert_ne!(first, second);
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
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
        assert!(
            !columns.tab_can_go_back(),
            "the title bar's Back is for what the tab showed before, not the page"
        );
        columns.tab_back();
        assert_eq!(columns.take_web_ask(&second), None);
        columns.go_back();
        assert_eq!(
            columns.active_tab(),
            Some(1),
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
            Some(1),
            "a link ⌘-pressed in a page waits behind it"
        );
        assert!(columns.tab_unseen(2));
        assert_eq!(columns.web_ids().len(), 3);
    }

    /// A link another program opens: from Home, where a page opened in front takes the window, one
    /// that waits leaves Home as it is, and is the one shown when the window comes forward for it.
    #[test]
    fn a_link_from_another_program_waits_and_shows_when_it_brought_the_window_forward() {
        let (_root, _metadata, mut columns) = columns();
        columns.open_web_from_outside("https://example.com/", Opening::Behind);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, None));
        assert!(columns.tab_unseen(0));
        columns.open_web_from_outside("https://docs.rs/", Opening::Behind);
        columns.show_waiting_page("https://docs.rs/");
        let shown = columns.web_shown().map(|(_, web)| web.address.clone());
        assert_eq!(shown.as_deref(), Some("https://docs.rs/"));
        assert_eq!(columns.tab_count(), 2, "the tab that waited, not another");

        columns.open_web_from_outside("https://crates.io/", Opening::Behind);
        let shown = columns.web_shown().map(|(_, web)| web.address.clone());
        assert_eq!(shown.as_deref(), Some("https://docs.rs/"), "it waits");
        columns.open_web_from_outside("https://crates.io/", Opening::Front);
        let shown = columns.web_shown().map(|(_, web)| web.address.clone());
        assert_eq!(shown.as_deref(), Some("https://crates.io/"));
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
        columns.close_tab(at.expect("a tab"));
        assert!(!columns.web_ids().contains(&back));
        columns.reopen_closed_tab();
        let (_, web) = columns.web_shown().expect("reopened");
        assert_eq!(web.address, "https://docs.rs/");
    }

    use crate::web::TABS;
}
