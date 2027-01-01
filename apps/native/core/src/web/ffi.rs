//! The boundary for web tabs (ADR-0028): the shell's web view asks what to load, what to follow
//! and where a download goes, and says what it shows; links pressed anywhere in the app ask
//! where they open (`web_follow`). The rules are in `web`; the tabs in `columns::web`.

use crate::columns::{Opening, WebAsk};
use crate::ffi::{interface_language, watch_open_columns, with_columns};
use crate::strings::{self, key};
use crate::web::{self, Follow, Go};
use crate::window::text_size::Step;
use std::path::PathBuf;

/// The web page the active tab shows, for its view: its id, which names the page's web view
/// as long as a tab shows it, the address to load when no view holds it yet, and how close it
/// is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct WebOpened {
    pub id: String,
    pub address: String,
    pub zoom: f64,
}

/// What the person reads in and around a web page.
pub struct WebWords {
    /// What the address field says before anything is typed in it.
    pub asks: &'static str,
    /// What the find field says before anything is typed in it.
    pub find: &'static str,
    /// What the pointer resting on each of the row's buttons is told; the last loads the page
    /// again, or while it loads stops it.
    pub back: &'static str,
    pub forward: &'static str,
    pub reload: &'static str,
    pub stop: &'static str,
    /// The notice when a download is written, and when one fails.
    pub downloaded: &'static str,
    pub download_failed: &'static str,
}

pub fn web_words() -> WebWords {
    let language = interface_language();
    WebWords {
        asks: strings::text(language, key::WEB_ADDRESS),
        find: strings::text(language, key::SESSIONS_FIND),
        back: strings::text(language, key::WEB_BACK),
        forward: strings::text(language, key::WEB_FORWARD),
        reload: strings::text(language, key::WEB_RELOAD),
        stop: strings::text(language, key::WEB_STOP),
        downloaded: strings::text(language, key::WEB_DOWNLOADED),
        download_failed: strings::text(language, key::WEB_DOWNLOAD_FAILED),
    }
}

/// The web page the active tab shows: a web tab's, or the page a web location file holds
/// (`opened_location`). `None` for anything else.
pub fn web_opened() -> Option<WebOpened> {
    let tab = with_columns(|columns| {
        let opened = columns.opened()?;
        let web = opened.web.as_ref();
        Some((
            opened.id.clone(),
            opened.kind,
            web.map(|web| (web.address.clone(), web.zoom)),
        ))
    })
    .flatten()?;
    match tab {
        (id, crate::workspace::EntryKind::Web, web) => {
            let (address, zoom) = web.unwrap_or_default();
            Some(WebOpened { id, address, zoom })
        }
        (id, _, web) => {
            let (_, address) = opened_location()?;
            let zoom = web.map_or(1.0, |(_, zoom)| zoom);
            Some(WebOpened { id, address, zoom })
        }
    }
}

/// The open file's id and the address it holds, when it is a web location file
/// (`web::location_in`) shown in its own view: not as its text, and only where web tabs are.
pub fn opened_location() -> Option<(String, String)> {
    if !web::TABS || crate::ffi::opened_as_text() == Some(true) {
        return None;
    }
    let (id, path) = with_columns(|columns| {
        let opened = columns.opened()?;
        if opened.kind != crate::workspace::EntryKind::File || !web::is_location(&opened.title) {
            return None;
        }
        let id = opened.id.clone();
        let path = columns.workspace().path_of(&id).ok()?;
        Some((id, path))
    })
    .flatten()?;
    Some((id, web::location_in(&path)?))
}

/// The ids of every web page a tab shows, in every space (`Columns::web_ids`).
pub fn web_ids() -> Vec<String> {
    with_columns(|columns| columns.web_ids()).unwrap_or_default()
}

/// The web view of page `id` shows `address`, titled `title`, and can go back or forward. The
/// window draws its tab again when that changed, in use or not: a page in a tab behind that
/// changes its title says so there.
pub fn web_reported(id: &str, address: &str, title: &str, back: bool, forward: bool) {
    let changed = with_columns(|columns| columns.web_reported(id, address, title, back, forward));
    if changed == Some(true) {
        crate::notify_shown();
    }
}

/// Page `id` is drawn at `zoom` now.
pub fn web_zoomed(id: &str, zoom: f64) {
    with_columns(|columns| columns.web_zoomed(id, zoom));
}

/// How close a page drawn at `now` is drawn after `step` (`web::zoomed`).
pub fn web_zoom_step(now: f64, step: Step) -> f64 {
    web::zoomed(now, step)
}

/// What was asked of page `id` from the menu bar and not yet carried out, taken once.
pub fn web_take_ask(id: &str) -> Option<WebAsk> {
    with_columns(|columns| columns.take_web_ask(id)).flatten()
}

/// What the address field's `text` opens (`web::typed`).
pub fn web_typed(text: &str) -> Option<String> {
    web::typed(text)
}

/// What the address field shows of `url` while it is not typed in (`web::shown`).
pub fn web_shows(url: &str) -> String {
    web::shown(url)
}

/// What the address field holds of `url` to type over (`web::typed_over`).
pub fn web_typed_over(url: &str) -> String {
    web::typed_over(url)
}

/// What the web view does with `url` (`web::go`).
pub fn web_go(url: &str, main_frame: bool, pressed: bool) -> Go {
    web::go(url, main_frame, pressed)
}

/// Whether a response is downloaded (`web::downloads`).
pub fn web_downloads(shows: bool, disposition: &str) -> bool {
    web::downloads(shows, disposition)
}

/// Where a download named `suggested` is written (`web::download_path`), its folder made
/// when it is missing.
pub fn web_download_path(suggested: &str) -> PathBuf {
    let folder = web::downloads_folder(|name| std::env::var(name).ok());
    let _ = std::fs::create_dir_all(&folder);
    web::download_path(&folder, suggested)
}

/// The website data store web tabs use (`web::STORE`); `None` in a check, whose web tabs keep
/// nothing, so it never reads or writes the person's sign-ins.
pub fn web_store() -> Option<[u8; 16]> {
    (!crate::launch::get().unattended).then_some(web::STORE)
}

/// What a web tab adds to its web view's name, from the version of the system's Safari
/// (`web::agent`).
pub fn web_agent(safari: Option<&str>) -> String {
    web::agent(safari)
}

/// The address row, the find field while it is open (`finding`) and the page in `frame`
/// (`web::layout`).
pub fn web_layout(frame: crate::board::Frame, finding: bool) -> web::Layout {
    web::layout(frame, finding)
}

/// Where a link to `address` opens, pressed with ⌥ (`elsewhere`) or not, while Northroom is the
/// default browser (`default`) or not (`web::follow`): a web tab beside the one in use, which
/// this opens, or the system. The shell hands `System` to the system's browser or mail app.
pub fn web_follow(address: &str, default: bool, elsewhere: bool) -> Follow {
    let follow = web::follow(address, default, elsewhere);
    if follow == Follow::Tab {
        web_open(address, Opening::Front);
    }
    follow
}

/// Opens `address` in a new web tab, in use (`Front`) or waiting behind the tab in use
/// (`Behind`, a link ⌘-pressed in a page). Returns the tab's id.
pub fn web_open(address: &str, place: Opening) -> Option<String> {
    let address = (!address.is_empty()).then_some(address);
    let id = with_columns(|columns| columns.open_web(address, place));
    watch_open_columns();
    crate::notify_changed();
    id
}

/// Closes every tab that shows page `id`, as a page that closes itself asks
/// (`window.close()`). With none left, Home shows.
pub fn web_close(id: &str) {
    with_columns(|columns| columns.close_tabs_of(id));
    crate::notify_changed();
}

/// Open Location… (⌘L, `Columns::open_location`).
pub fn web_open_location() {
    with_columns(crate::columns::Columns::open_location);
    crate::notify_changed();
}

/// Asks the page the active tab shows to carry out `ask`. False when it shows none.
pub fn web_ask(ask: WebAsk) -> bool {
    let asked = with_columns(|columns| columns.ask_web(ask)).unwrap_or(false);
    if asked {
        crate::notify_changed();
    }
    asked
}

/// The address of the web page the active tab shows, once it has one.
pub fn web_address() -> Option<String> {
    with_columns(|columns| columns.web_shown().map(|(_, web)| web.address.clone()))
        .flatten()
        .filter(|address| !address.is_empty())
}

/// Whether the active tab shows a web page.
pub fn web_showing() -> bool {
    with_columns(|columns| columns.web_shown().is_some()).unwrap_or(false)
}

/// Whether Open Location… can run: where web tabs are and a drive is open.
pub fn web_locates() -> bool {
    web::TABS && with_columns(|_| ()).is_some()
}
