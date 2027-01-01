//! The drive as the sidebar's tree and the tabs beside it. The tree lists the drive's own
//! folder, and each folder opened in place lists its files under its row. The state is here,
//! not in a shell: which folders are open, what is selected, the open tabs and the file or
//! session each one shows.

use crate::archive::Compress;
use crate::drive::history::{History, Step};
use crate::list::row_pointer::{Chosen, Mode, Selected};
use crate::strings::Message;
use crate::workspace::{DriveError, DriveResult, Entry, EntryKind, Location, Trashed, Workspace};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

mod arrivals;
mod look;
mod shared;
mod web;
mod widgets;
pub use arrivals::{Arrival, Arrivals, HandedOn};
pub use look::DriveLook;
use shared::TabsKept;
pub use shared::{merge, read_tabs, SharedTab, Shows, TabsTold};
pub use web::{WebAsk, WebShown};
pub use widgets::{Arrangement, KeptDock, Widget, WidgetAction};

/// What the tree shows of a row, for choosing among its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListShown {
    /// The file's id; a row standing in for an open folder's files has a key of its own.
    pub key: String,
    /// The file's name as the row shows it.
    pub name: String,
    /// The words standing in for an open folder's files: such a row is no file.
    pub placeholder: bool,
    /// A file the system lets move.
    pub movable: bool,
    /// A folder, whose files the tree lists under it when it is open.
    pub holds_files: bool,
    pub depth: u32,
    pub parent: Location,
}

impl ListShown {
    pub fn of(row: &ListRow) -> Self {
        let placeholder = row.placeholder.is_some();
        Self {
            // A placeholder's entry is the folder it stands in, so it is keyed apart from it.
            key: if placeholder {
                format!("{}\0inside", row.entry.id)
            } else {
                row.entry.id.clone()
            },
            name: row.entry.title.clone(),
            placeholder,
            movable: !placeholder && row.entry.protection.is_none(),
            holds_files: !placeholder && row.entry.kind.holds_files(),
            depth: row.depth,
            parent: row.parent.clone(),
        }
    }
}

/// The folder the tree's commands act in for `selected`: their folder when all of them sit in
/// one folder opened in place, otherwise `None` (the drive's own).
pub fn list_scope(rows: &[ListShown], selected: &[usize]) -> Option<Location> {
    let chosen: Vec<&ListShown> = selected.iter().filter_map(|&row| rows.get(row)).collect();
    if chosen.iter().any(|row| row.depth == 0) {
        return None;
    }
    let mut parents = chosen.iter().map(|row| &row.parent);
    let first = parents.next()?;
    parents.all(|parent| parent == first).then(|| first.clone())
}

/// What a right click on the tree's row `clicked` acts in and on: the clicked file's folder
/// when it is opened in place (`None`: the drive's own), and the selected files in that folder.
pub fn list_menu(
    rows: &[ListShown],
    selected: &[usize],
    clicked: usize,
) -> (Option<Location>, Vec<usize>) {
    let row = &rows[clicked];
    let scope = (row.depth > 0).then(|| row.parent.clone());
    let group = selected
        .iter()
        .copied()
        .filter(|&at| !rows[at].placeholder && rows[at].parent == row.parent)
        .collect();
    (scope, group)
}

/// The file or session a tab shows beside the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub id: String,
    pub kind: EntryKind,
    pub title: String,
    /// The terminal files opened with it, side by side, it among them, by id and name in
    /// their folder's order; empty for a file open alone.
    pub together: Vec<(String, String)>,
    /// Opened by its card's play button: the film or video starts playing as its view opens
    /// (`take_starts_playing`).
    pub starts_playing: bool,
    /// How far down its view was scrolled when last shown, in points, so the tab shows it there
    /// again (`keep_opened_scroll`).
    scroll: f64,
    /// What a web page shown in place of a file says of itself, as its web view last reported
    /// it (`Columns::web_reported`): a web tab's, or a web location file's (ADR-0028).
    pub web: Option<WebShown>,
}

impl Opened {
    /// `entry`, a file of the drive, as a tab shows it.
    fn of(entry: Entry) -> Self {
        Self {
            id: entry.id,
            kind: entry.kind,
            title: entry.title,
            together: Vec::new(),
            starts_playing: false,
            scroll: 0.0,
            web: None,
        }
    }
}

/// A tab closed lately, as Reopen Closed Tab brings it back: where it stood among the tabs
/// and what it showed.
#[derive(Clone, Debug, PartialEq)]
struct ClosedTab {
    at: usize,
    /// The id of the file or session it showed.
    opened: Option<String>,
    /// How far down that was scrolled (`Opened::scroll`).
    scroll: f64,
    /// It showed Settings.
    settings: bool,
    /// It was a web tab showing this address (ADR-0028).
    web: Option<String>,
}

/// How many closed tabs Reopen Closed Tab can go back through.
const CLOSED_TABS_KEPT: usize = 20;

/// The open tabs, kept as the app quits so the next launch opens them again (`keep_tabs`).
const TABS_FILE: &str = "tabs.json";

/// The open tabs as kept for the next launch, and which was active. Places are paths, which
/// outlast a file replaced by a save; they are found again by path at launch.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct KeptTabs {
    tabs: Vec<KeptTab>,
    active: usize,
    /// Home was showing. A version before 2026-12-23 kept Home as a tab that shows nothing.
    #[serde(default)]
    home: bool,
    /// The tabs put away by a version that showed one folder of the drive at a time, each
    /// folder with tabs of its own (until 2026-12-21). Only read: they open after `tabs`
    /// (`with_put_away`), and the next keeping leaves them out.
    #[serde(default, skip_serializing)]
    away: Vec<PutAway>,
    /// The tabs as the computer whose drive it is last had them too (`Columns::tabs_agreed`). Kept
    /// with the tabs here, so what was done to them with no link is still known at the next one.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "read_tabs"
    )]
    agreed: Vec<SharedTab>,
}

impl KeptTabs {
    /// The tabs to open: the kept ones, then the ones put away (`away`), so a person who had
    /// tabs in several folders of the drive has them all in the one row and loses none. A
    /// put-away tab that showed nothing, or shows what an earlier tab shows, is left out.
    fn with_put_away(mut self) -> Self {
        let put_away = std::mem::take(&mut self.away);
        for tab in put_away.into_iter().flat_map(|folder| folder.tabs) {
            let shows_something = tab.shows() != KeptTab::default().shows();
            if shows_something && self.tabs.iter().all(|open| open.shows() != tab.shows()) {
                self.tabs.push(tab);
            }
        }
        self
    }
}

/// The tabs a folder had while another was shown, as a version before 2026-12-21 kept them.
#[derive(Debug, Default, PartialEq, serde::Deserialize)]
struct PutAway {
    tabs: Vec<KeptTab>,
}

/// Writes `value` as `name` in `directory`, whole or not at all: staged beside it, then moved
/// over it.
fn write_kept(
    directory: &std::path::Path,
    name: &str,
    value: &impl serde::Serialize,
) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(directory)?;
    let staged = directory.join(format!("{name}.writing"));
    std::fs::write(&staged, text)?;
    std::fs::rename(staged, directory.join(name))
}

/// One kept tab: what a closed tab keeps (`ClosedTab`), by path. A field the file does not
/// have reads as nothing, and one this version does not know is passed over.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct KeptTab {
    /// The file shown. The flag is always false; it keeps the file's shape.
    opened: Option<(std::path::PathBuf, bool)>,
    /// The session shown in place of a file, by its id (`sessions::open`). The flag is always
    /// false; it keeps the file's shape.
    session: Option<(String, bool)>,
    /// How far down what it shows was scrolled (`Opened::scroll`).
    scroll: f64,
    /// The tab showed Settings.
    settings: bool,
    /// The address a web tab showed (ADR-0028).
    web: Option<String>,
    /// When it was last opened (`Tab::opened_at`), and whether it waits for the person: they may be
    /// on another computer, which hears of it from the next launch too.
    opened_at: u64,
    unseen: bool,
}

impl KeptTab {
    /// What the tab shows, wherever it was scrolled to.
    fn shows(&self) -> (Option<&std::path::Path>, Option<&str>, bool, Option<&str>) {
        (
            self.opened.as_ref().map(|(path, _)| path.as_path()),
            self.session.as_ref().map(|(id, _)| id.as_str()),
            self.settings,
            self.web.as_deref(),
        )
    }
}

/// Where a live page shows.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageIn {
    Tab,
    /// Pinned to Home.
    Widget,
}

/// The next number of `TABS_OPENED`. Home has 0.
fn next_opened() -> u64 {
    TABS_OPENED.fetch_add(1, Ordering::Relaxed) + 1
}

/// A tab's id, unique among the tabs opened since the app started. It stays the same whatever the tab
/// shows and wherever it moves in the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabId(pub(crate) u64);

/// Where a file another program opens goes among the tabs (`Columns::open_from_outside`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// Its tab is the one in use from then on.
    Front,
    /// Its tab waits beside the one in use, which stays in use, and is marked until the person
    /// goes to it (`tab_unseen`): what the window shows is theirs to change (`Arrivals`).
    Behind,
}

/// One open place: what it shows beside the tree, and what it showed before and after.
struct Tab {
    id: TabId,
    opened: Option<Opened>,
    /// What the tab showed before this, oldest first.
    past: Vec<Opened>,
    /// What Back went back from, nearest first.
    future: Vec<Opened>,
    /// The Settings tab: it shows Settings in the window's place. Showing a file or a session
    /// in it makes it that one's tab.
    settings: bool,
    /// Another program opened a file in it behind the tab in use, or in the one in use itself while
    /// the person may have been at another computer, and they have not been to it since, on any
    /// computer (`Opening::Behind`).
    unseen: bool,
    /// When it was last opened (`SharedTab::opened`).
    opened_at: u64,
}

impl Tab {
    fn new(id: TabId) -> Self {
        Self {
            id,
            opened: None,
            past: Vec::new(),
            future: Vec::new(),
            settings: false,
            unseen: false,
            opened_at: 0,
        }
    }

    /// Whether it shows a file, a session, a web page or Settings, as every tab in the row does.
    fn shows_something(&self) -> bool {
        self.settings || self.opened.is_some()
    }
}

/// What stands in the tree for an open folder's files when it shows none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placeholder {
    /// The folder holds nothing: "Empty folder".
    Empty,
    /// The folder could not be read.
    Unreadable,
    /// Another computer has not said yet what is in it: "Opening…".
    Opening,
    /// It can't be asked now.
    OutOfReach,
}

impl Placeholder {
    /// What the row says, in `language`.
    pub fn words(self, language: &str) -> &'static str {
        crate::strings::text(
            language,
            match self {
                Self::Empty => crate::strings::key::COLUMNS_EMPTY_FOLDER,
                Self::Unreadable => crate::strings::key::COLUMNS_FOLDER_UNREADABLE,
                Self::Opening => crate::strings::key::COLUMNS_FOLDER_OPENING,
                Self::OutOfReach => crate::strings::key::COMPUTER_OUT_OF_REACH,
            },
        )
    }
}

/// One row of the tree: a file, or the words that stand in for an open folder's files.
pub struct ListRow {
    /// A chosen icon replaces the file's usual glyph or thumbnail.
    pub icon: Option<crate::glyph::Glyph>,
    pub entry: Entry,
    /// How many open folders the row is inside; 0 for the drive's own files.
    pub depth: u32,
    /// Whether the row is a folder whose files are listed under it.
    pub expanded: bool,
    /// The folder the row's file is in.
    pub parent: Location,
    /// What stands in for an open folder's files ("Empty folder"); such a row is no file.
    pub placeholder: Option<Placeholder>,
}

/// What ← or → does on a row of the tree (`list_expand_step`, `list_collapse_step`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListStep {
    /// The folder with this id opens in place, or closes.
    Toggle(String),
    /// The keys move to this row.
    Focus(usize),
    Stay,
}

/// → on row `row`: a folder opens in place, or the keys go to its first row when
/// it is open.
pub fn list_expand_step(rows: &[ListRow], row: usize) -> ListStep {
    let Some(at) = rows.get(row) else {
        return ListStep::Stay;
    };
    if !at.entry.kind.holds_files() || at.placeholder.is_some() {
        return ListStep::Stay;
    }
    if !at.expanded {
        return ListStep::Toggle(at.entry.id.clone());
    }
    match rows.get(row + 1) {
        Some(next) if next.depth > at.depth && next.placeholder.is_none() => {
            ListStep::Focus(row + 1)
        }
        _ => ListStep::Stay,
    }
}

/// ← on row `row`: an open folder closes, or the keys go to the row of the folder it is in.
pub fn list_collapse_step(rows: &[ListRow], row: usize) -> ListStep {
    let Some(at) = rows.get(row) else {
        return ListStep::Stay;
    };
    if at.expanded {
        return ListStep::Toggle(at.entry.id.clone());
    }
    match rows[..row].iter().rposition(|above| above.depth < at.depth) {
        Some(parent) if at.depth > 0 => ListStep::Focus(parent),
        _ => ListStep::Stay,
    }
}

/// Whether `entry`'s bytes may be read. A link that leads outside the drive is listed but not
/// read, as is a file whose protection could not be read.
fn is_readable(entry: &Entry) -> bool {
    entry.protection != Some(crate::workspace::Protection::Unavailable)
}

/// The new name for a rename typed as `typed`, trimmed. `None` when that is empty or unchanged,
/// so the file is left alone.
pub fn renamed_title<'a>(current: &str, typed: &'a str) -> Option<&'a str> {
    let title = typed.trim();
    (!title.is_empty() && title != current).then_some(title)
}

/// How a person left the drive looking, kept for the drive so it is the same next time.
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ViewChoices {
    hidden_shown: bool,
    /// The share of the sidebar its sessions list takes, once the person drags the line above
    /// it; absent until then, and the list has half
    /// (`window::sessions_list_height`).
    sessions_dragged: Option<f64>,
    /// How wide the person dragged the sidebar; absent means `window::SIDEBAR_WIDTH`.
    sidebar_width: Option<f64>,
    /// The sidebar is put away, and what a tab shows takes the whole window.
    sidebar_hidden: bool,
    /// The pinned pages; absent with none.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "widgets::read_dock"
    )]
    widgets: Option<widgets::KeptDock>,
}

/// Where a drive's `ViewChoices` are kept, in its metadata directory.
const VIEW_CHOICES_FILE: &str = "view.json";

/// How many tabs, and web tabs, were opened since the app started, in every drive there is: the
/// window knows a tab's view by its id, and shows one drive and then another (`places`).
static TABS_OPENED: AtomicU64 = AtomicU64::new(0);

/// A drive open in the window: its tree, its tabs and its sessions.
pub struct Columns {
    workspace: Workspace,
    /// The key of the computer whose drive it is, kept here as a folder (`remote::reach`);
    /// `None` for this one's.
    computer: Option<String>,
    tabs: Vec<Tab>,
    /// The active tab, or while Home shows the one used last.
    active: usize,
    /// Home, which is no tab of the row: it shows no file or session, and is always there.
    home: Tab,
    at_home: bool,
    /// The person came to the active tab from Home, where closing it takes them back
    /// (`close_tab`).
    from_home: bool,
    /// The share of the sidebar its sessions list takes, once dragged
    /// (`window::sessions_list_height`).
    sessions_share: Option<f64>,
    /// How wide the person left the sidebar (`window::sidebar_width`).
    sidebar_width: f64,
    /// The sidebar is put away (`toggle_sidebar`).
    sidebar_hidden: bool,
    dock: Option<widgets::Dock>,
    /// The changes made to Home's widgets, to undo and redo there (`undo_widgets`).
    widgets_past: widgets::Past,
    /// How the drive looks as the computer whose it is last said (`follow_look`); `None` once it
    /// was made to look otherwise here.
    look_taken: Option<DriveLook>,
    /// The tabs of another computer's drive as that computer and this one last both had them
    /// (`shared::merge`), and those of this one's as last told, at which `revision`.
    tabs_agreed: Vec<SharedTab>,
    tabs_told: Option<(u64, Vec<SharedTab>)>,
    /// The tabs as last kept for the next launch (`keep_changed_tabs`).
    tabs_kept: TabsKept,
    /// The drive's own folder as listed: the top of the tree, the same in every tab.
    top: Arc<[Entry]>,
    /// Like the top, expanded folders keep their listing across tab and selection changes.
    /// Refresh replaces these together, before tabs look up any renamed files.
    children: std::collections::HashMap<String, Arc<[Entry]>>,
    /// The folders opened in place in the tree, by id.
    expanded: std::collections::HashSet<String>,
    /// The tree's rows as the shell last showed them, what is chosen among them, and the
    /// folder its commands act in (`None`: the drive's own; see `list_scope`).
    shown: Vec<ListShown>,
    chosen: Chosen,
    scope: Option<Location>,
    /// The letters typed lately to find a row by its name.
    typed: crate::list::row_keys::Typed,
    /// Goes up whenever the tree, the open file or a tab changes, so a shell knows to redraw.
    revision: u64,
    /// A file opened that goes to its own application (`FileRead::External`): its path,
    /// until the shell takes it to open.
    elsewhere: Option<std::path::PathBuf>,
    /// The drive changes made here, to undo and redo (`drive::history`).
    history: History,
    /// The tabs closed lately, the last closed last (`reopen_closed_tab`).
    closed: Vec<ClosedTab>,
    /// The sessions open in the drive (`sessions::open`): none is a file.
    sessions: crate::sessions::open::Open,
    /// What the person asked of the page a web tab shows, by the tab's id, until its view
    /// carries it out (`take_web_ask`).
    web_asked: Option<(String, WebAsk)>,
}

impl Columns {
    /// Opens `workspace` as the window shows it: the tree listed, the sidebar and hidden files
    /// as they were left, and the tabs open at the last quit open again.
    pub fn open(mut workspace: Workspace) -> DriveResult<Self> {
        // What was chosen last time, before the first listing: hidden files may be shown.
        let kept: Option<ViewChoices> =
            std::fs::read_to_string(workspace.metadata_directory().join(VIEW_CHOICES_FILE))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok());
        if let Some(kept) = &kept {
            workspace.set_hidden_shown(kept.hidden_shown);
        }
        let mut columns = Self {
            workspace,
            computer: None,
            tabs: Vec::new(),
            active: 0,
            home: Tab::new(TabId(0)),
            at_home: true,
            from_home: false,
            sessions_share: None,
            sidebar_width: crate::window::SIDEBAR_WIDTH,
            sidebar_hidden: false,
            dock: None,
            widgets_past: widgets::Past::default(),
            look_taken: None,
            tabs_agreed: Vec::new(),
            tabs_told: None,
            tabs_kept: TabsKept::default(),
            top: Arc::default(),
            children: Default::default(),
            expanded: std::collections::HashSet::new(),
            shown: Vec::new(),
            chosen: Chosen::default(),
            scope: None,
            typed: crate::list::row_keys::Typed::default(),
            revision: 1,
            elsewhere: None,
            history: History::default(),
            closed: Vec::new(),
            sessions: crate::sessions::open::Open::default(),
            web_asked: None,
        };
        columns.sessions =
            crate::sessions::open::Open::read(columns.workspace.metadata_directory());
        crate::sessions::open::Open::forget_recent_conversations(
            columns.workspace.metadata_directory(),
        );
        if let Some(kept) = kept {
            columns.choose_as(kept);
        }
        columns.top = columns.workspace.all_contents(&Location::ROOT)?.into();
        // The tabs open at the last quit come back; with none, Home shows.
        let kept: Option<KeptTabs> =
            std::fs::read_to_string(columns.workspace.metadata_directory().join(TABS_FILE))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok());
        columns.restore_tabs(kept.unwrap_or_default().with_put_away());
        columns.choose_opened();
        Ok(columns)
    }

    /// The key of the computer whose drive this is; `None` for this one's.
    pub fn computer(&self) -> Option<&str> {
        self.computer.as_deref()
    }

    /// This is the drive of the computer with `key`.
    pub fn is_of(&mut self, key: &str) {
        self.computer = Some(key.to_owned());
    }

    /// Takes the place of `before` in the window, which stays as it is laid out: its sidebar is as
    /// wide, and as much of it is the sessions'.
    pub fn sits_as(&mut self, before: &Self) {
        self.sidebar_hidden = before.sidebar_hidden;
        self.sidebar_width = before.sidebar_width;
        self.sessions_share = before.sessions_share;
        self.keep_choices();
    }

    /// Shows the window as `kept` says it was left: its pinned pages, and the sidebar's width,
    /// its sessions list's share and whether it is put away.
    fn choose_as(&mut self, kept: ViewChoices) {
        self.restore_widgets(kept.widgets);
        self.sidebar_hidden = kept.sidebar_hidden;
        self.sessions_share = kept
            .sessions_dragged
            .filter(|share| (0.0..=1.0).contains(share));
        if let Some(width) = kept.sidebar_width.filter(|width| width.is_finite()) {
            self.sidebar_width = width;
        }
    }

    /// Opens `kept`'s tabs again in their order, each showing what it showed, and makes the
    /// kept one active, unless Home was showing. A tab whose file is gone does not come back.
    fn restore_tabs(&mut self, kept: KeptTabs) {
        self.tabs_agreed = kept.agreed;
        for tab in kept.tabs {
            let file = tab.opened.as_ref().map(|(path, _)| path.clone());
            let session = tab.session.as_ref().map(|(id, _)| id.clone());
            let showed = file
                .map(Shows::File)
                .or_else(|| session.map(Shows::Session));
            let opened = tab
                .opened
                .and_then(|(path, _)| self.workspace.id_at(&path).ok())
                .or(tab.session.map(|(id, _)| id));
            let closed = ClosedTab {
                at: self.tabs.len(),
                opened,
                scroll: tab.scroll,
                settings: tab.settings,
                web: tab.web.filter(|_| crate::web::TABS),
            };
            self.place_tab(closed);
            if let Some(placed) = self.tabs.last_mut() {
                (placed.opened_at, placed.unseen) = (tab.opened_at, tab.unseen);
                if !placed.shows_something() {
                    self.was_not_closed(showed.as_ref());
                }
            }
        }
        self.active = kept.active.min(self.tabs.len().saturating_sub(1));
        self.at_home = kept.home || self.tabs.is_empty();
        self.from_home = false;
        self.drop_empty_tabs();
        self.tabs_kept = self.tabs_to_keep();
    }

    /// Keeps the open tabs for the next launch (`restore_tabs`). A failure to write is only
    /// reported: the next launch then opens the tabs kept before.
    pub fn keep_tabs(&mut self) {
        self.tabs_kept = self.tabs_to_keep();
        let tabs = self.tabs.iter();
        let kept = KeptTabs {
            tabs: tabs.map(|tab| self.kept_tab(tab)).collect(),
            active: self.active,
            home: self.at_home,
            away: Vec::new(),
            agreed: self.tabs_agreed.clone(),
        };
        let directory = self.workspace.metadata_directory().to_path_buf();
        if let Err(error) = write_kept(&directory, TABS_FILE, &kept) {
            eprintln!("the tabs were not kept: {error}");
        }
    }

    /// `tab` by path: the file or session it shows, or that it shows Settings. A file that is away
    /// just now is kept too: it may only be written anew.
    fn kept_tab(&self, tab: &Tab) -> KeptTab {
        let opened = tab.opened.as_ref();
        let file = opened.and_then(|opened| self.workspace.listed_path(&opened.id));
        let session = opened.filter(|opened| opened.kind == EntryKind::Terminal);
        KeptTab {
            opened: file.map(|path| (path.to_owned(), false)),
            session: session.map(|opened| (opened.id.clone(), false)),
            scroll: opened.map_or(0.0, |opened| opened.scroll),
            settings: tab.settings,
            web: opened.and_then(web::kept_address),
            opened_at: tab.opened_at,
            unseen: tab.unseen,
        }
    }

    /// Keeps how the drive looks, so it opens the same way next time. A failure to write is
    /// only reported: the choice still holds for this run.
    fn keep_choices(&mut self) {
        let choices = ViewChoices {
            widgets: self.kept_widgets(),
            hidden_shown: self.workspace.hidden_shown(),
            sessions_dragged: self.sessions_share,
            sidebar_width: (self.sidebar_width != crate::window::SIDEBAR_WIDTH)
                .then_some(self.sidebar_width),
            sidebar_hidden: self.sidebar_hidden,
        };
        let directory = self.workspace.metadata_directory();
        if let Err(error) = write_kept(directory, VIEW_CHOICES_FILE, &choices) {
            eprintln!("the view was not kept: {error}");
        }
    }

    /// Shows the files whose names start with a dot, or hides them again, as Finder's ⇧⌘.
    /// does. Returns whether they are shown now.
    pub fn toggle_hidden(&mut self) -> DriveResult<bool> {
        let shown = !self.workspace.hidden_shown();
        self.workspace.set_hidden_shown(shown);
        self.keep_choices();
        self.refresh()?;
        Ok(shown)
    }

    /// A tab not opened before, which shows nothing beside the sidebar yet.
    fn new_tab(&mut self) -> Tab {
        Tab {
            opened_at: self.opened_now(0),
            ..Tab::new(TabId(next_opened()))
        }
    }

    /// Puts `tab` in the row beside the one used last and makes it active.
    fn add_tab(&mut self, tab: Tab) {
        self.saw_tab_in_use();
        let at = self.beside();
        self.tabs.insert(at, tab);
        self.go_to_tab(at);
        self.revision += 1;
    }

    /// Makes the tab at `index` the active one, come to from Home or from another tab.
    fn go_to_tab(&mut self, index: usize) {
        self.active = index;
        self.from_home = std::mem::replace(&mut self.at_home, false);
    }

    /// The place in the row beside the tab used last, where a new one opens.
    fn beside(&self) -> usize {
        (self.active + 1).min(self.tabs.len())
    }

    /// The active tab, or Home.
    fn tab(&self) -> &Tab {
        match self.at_home {
            true => &self.home,
            false => &self.tabs[self.active],
        }
    }

    /// The active tab, or Home, to change.
    fn tab_mut(&mut self) -> &mut Tab {
        match self.at_home {
            true => &mut self.home,
            false => &mut self.tabs[self.active],
        }
    }

    /// Shows `opened` in the active tab in place of what it showed, which Back returns to. From
    /// Home it takes a tab of its own, and Home stays as it was. The tree selects its row
    /// (`choose_opened`).
    fn show_opened(&mut self, mut opened: Opened) {
        if self.at_home {
            let tab = self.new_tab();
            self.add_tab(tab);
        }
        let tab = self.tab_mut();
        tab.settings = false;
        match tab.opened.take() {
            // Shown again where it is: it stays where it was scrolled.
            Some(before) if before.id == opened.id => opened.scroll = before.scroll,
            Some(before) => {
                tab.past.push(before);
                tab.future.clear();
            }
            None => {}
        }
        tab.opened = Some(opened);
        self.revision += 1;
        self.choose_opened();
    }

    /// The tree selects the row of what the active tab shows, so the row and the tab agree:
    /// the folders a file is in open in place, so its row is listed. A session, which no row
    /// lists, and Home leave nothing selected.
    fn choose_opened(&mut self) {
        let id = self.tab().opened.as_ref().map(|opened| opened.id.clone());
        let placed = id.as_ref().and_then(|id| self.workspace.place_of(id).ok());
        if let Some(placed) = placed {
            self.open_folders(&placed.folders);
        }
        self.chosen = match id {
            Some(id) => Chosen {
                ids: vec![id.clone()],
                anchor: Some(id.clone()),
                focus: Some(id),
            },
            None => Chosen::default(),
        };
    }

    /// The file `id` as a tab shows it. `None` when it has gone, its folder does not list it
    /// (a hidden file), or it is a folder, which only the tree shows.
    fn opened_of(&mut self, id: &str) -> Option<Opened> {
        let folder = self.workspace.place_of(id).ok()?.folder;
        let entry = self.workspace.entry_in(&folder, id).ok()??;
        (!entry.kind.holds_files()).then(|| Opened::of(entry))
    }

    /// Shows the file or the session `id` in the active tab. One that has gone leaves the tab
    /// as it is.
    fn show_id(&mut self, id: &str) {
        if self.sessions.get(id).is_some() {
            self.open_session(id);
        } else if let Some(opened) = self.opened_of(id) {
            self.show_opened(opened);
        }
    }

    /// Whether what a tab showed, the file or session `id`, is still there to show again.
    fn still_there(&mut self, id: &str) -> bool {
        self.sessions.get(id).is_some() || self.workspace.place_of(id).is_ok()
    }

    /// Whether `opened`, which a tab showed, is still there to show again: a web page always
    /// is, since its address is kept with it.
    fn still_there_of(&mut self, opened: &Opened) -> bool {
        opened.kind == EntryKind::Web || self.still_there(&opened.id)
    }

    /// Back returns to what the tab showed before, or in a web page to the page it showed
    /// before (ADR-0028). It is unavailable in a tab that has shown nothing else, and in
    /// Settings.
    pub fn can_go_back(&self) -> bool {
        self.tab_can_go_back() || (!self.tab().settings && web::can_step(self.tab(), WebAsk::Back))
    }

    /// Whether the tab showed something before this, which the title bar's Back shows again. A
    /// web page's own history is its row's to walk (`web::Ways`).
    pub fn tab_can_go_back(&self) -> bool {
        let tab = self.tab();
        !tab.settings && !tab.past.is_empty()
    }

    /// Whether the tree is put away, so what a tab shows takes the whole window.
    pub fn sidebar_hidden(&self) -> bool {
        self.sidebar_hidden
    }

    /// Puts the tree away, or brings it back, and keeps that for next time.
    pub fn toggle_sidebar(&mut self) {
        self.sidebar_hidden = !self.sidebar_hidden;
        self.revision += 1;
        self.keep_choices();
    }

    /// The share of the sidebar its sessions list takes, once the person dragged the line
    /// above it (`window::sessions_list_height`).
    pub fn sessions_share(&self) -> Option<f64> {
        self.sessions_share
    }

    /// Sets the share as a drag moves the line above the sessions list, or forgets it (`None`,
    /// a double click), and keeps it for next time (`keep`) when the drag ends. The list is
    /// placed again by the shell; no revision.
    pub fn set_sessions_share(&mut self, share: Option<f64>, keep: bool) {
        if share.is_none_or(|share| (0.0..=1.0).contains(&share)) {
            self.sessions_share = share;
        }
        if keep {
            self.keep_choices();
        }
    }

    /// How wide the person left the sidebar (`window::sidebar_width` keeps it in the window).
    pub fn sidebar_width(&self) -> f64 {
        self.sidebar_width
    }

    /// Sets the sidebar's width as a drag moves its edge, and keeps it for next time (`keep`)
    /// when the drag ends. The window is laid out again by the shell; no revision.
    pub fn set_sidebar_width(&mut self, width: f64, keep: bool) {
        if width.is_finite() {
            self.sidebar_width = width;
        }
        if keep {
            self.keep_choices();
        }
    }

    /// The drive's own files as listed, by name.
    pub fn top(&self) -> &[Entry] {
        &self.top
    }

    /// The tree's rows: the drive's own files by name, and the files of each folder opened in
    /// place nested one level deeper under its row, as in Finder's list.
    pub fn list_rows(&mut self) -> Vec<ListRow> {
        let mut rows = Vec::new();
        self.push_list_rows(&mut rows, self.top.clone(), &Location::ROOT, 0);
        rows
    }

    /// Adds `entries`, the files of `parent`, to `rows` at `depth`, each open folder followed
    /// by its own files or the words that stand in for them.
    fn push_list_rows(
        &mut self,
        rows: &mut Vec<ListRow>,
        entries: Arc<[Entry]>,
        parent: &Location,
        depth: u32,
    ) {
        for entry in entries.iter() {
            let expanded = entry.kind.holds_files() && self.expanded.contains(&entry.id);
            rows.push(ListRow {
                icon: self.workspace.icon(&entry.id, entry.kind.holds_files()),
                depth,
                expanded,
                parent: parent.clone(),
                placeholder: None,
                entry: entry.clone(),
            });
            if !expanded {
                continue;
            }
            let inside = Location {
                folder_id: Some(entry.id.clone()),
            };
            let placeholder = match self.children_of(&inside) {
                Ok(children) if children.is_empty() => Some(self.why_empty(&entry.id)),
                Ok(children) => {
                    self.push_list_rows(rows, children, &inside, depth + 1);
                    None
                }
                Err(_) => Some(Placeholder::Unreadable),
            };
            if let Some(placeholder) = placeholder {
                rows.push(ListRow {
                    icon: None,
                    entry: entry.clone(),
                    depth: depth + 1,
                    expanded: false,
                    parent: inside,
                    placeholder: Some(placeholder),
                });
            }
        }
    }

    /// Why the folder `id` shows no files: there are none, or another computer has not said.
    fn why_empty(&mut self, id: &str) -> Placeholder {
        use crate::remote::reach::Standing;
        if self.computer.is_none() {
            return Placeholder::Empty;
        }
        let path = self.workspace.path_of(id);
        match path
            .ok()
            .and_then(|path| crate::remote::app::unlisted(&path))
        {
            None => Placeholder::Empty,
            Some(Standing::OutOfReach) => Placeholder::OutOfReach,
            Some(_) => Placeholder::Opening,
        }
    }

    fn children_of(&mut self, inside: &Location) -> DriveResult<Arc<[Entry]>> {
        let Some(id) = inside.folder_id.as_ref() else {
            return Ok(self.top.clone());
        };
        if let Some(children) = self.children.get(id) {
            return Ok(children.clone());
        }
        let children: Arc<[Entry]> = self.workspace.all_contents(inside)?.into();
        self.children.insert(id.clone(), children.clone());
        Ok(children)
    }

    /// Opens the file `id` listed in `parent`, as Return or a double click on its row does: a
    /// folder opens in place, or closes; a file shows beside the tree, unless the window cannot
    /// show it, when it opens in its own application and the tab stays as it was.
    pub fn open_in(&mut self, parent: &Location, id: &str) -> DriveResult<()> {
        let Some(entry) = self.workspace.entry_in(parent, id)? else {
            return Ok(());
        };
        if entry.kind.holds_files() {
            self.toggle_expanded(id);
            return Ok(());
        }
        if !is_readable(&entry) {
            return Ok(());
        }
        if let Some(path) = self.opens_elsewhere(entry.kind, &entry.id) {
            self.elsewhere = Some(path);
            return Ok(());
        }
        if !self.select_tab_of(id) {
            self.show_opened(Opened::of(entry));
        }
        Ok(())
    }

    /// Opens a folder in place in the tree, or closes it.
    pub fn toggle_expanded(&mut self, id: &str) {
        if self.expanded.remove(id) {
            // Descendants can change while their parent is closed.
            self.children.clear();
        } else {
            self.expanded.insert(id.to_owned());
        }
        self.revision += 1;
    }

    /// Opens a file at the top of the tree by its id (`open_in`).
    pub fn open_in_folder(&mut self, id: &str) -> DriveResult<()> {
        self.open_in(&Location::ROOT, id)
    }

    /// Goes to `path` in the active tab: a folder opens in the tree with the folders it is in,
    /// and is selected; a file opens as Return on its row opens it (`open_in`), its folders
    /// open too. Handles paths other programs and agents ask the app to open
    /// (`open -a Northroom <path>`). Refused when `path` is outside the drive.
    pub fn go_to_path(&mut self, path: &std::path::Path) -> DriveResult<()> {
        // An external open can arrive before the file watcher.
        self.children.clear();
        if crate::workspace::lists_as_folder(path) {
            let folder = self.workspace.location_at(path)?;
            let folders = self.workspace.path(&folder)?;
            self.open_folders(&folders);
            self.chosen = match folder.folder_id {
                Some(id) => Chosen {
                    ids: vec![id.clone()],
                    anchor: Some(id.clone()),
                    focus: Some(id),
                },
                None => Chosen::default(),
            };
            return Ok(());
        }
        let id = self.workspace.id_at(path)?;
        let placed = self.workspace.place_of(&id)?;
        self.open_folders(&placed.folders);
        self.open_in(&placed.folder, &id)
    }

    /// Opens each of `folders` in place in the tree, so what is inside the last one is listed.
    fn open_folders(&mut self, folders: &[crate::workspace::Crumb]) {
        let ids = folders
            .iter()
            .filter_map(|crumb| crumb.location.folder_id.clone());
        self.expanded.extend(ids);
        self.revision += 1;
    }

    /// Opens `path` for another program or an agent (`open -a Northroom <path>`). A folder opens
    /// in the tree. A file shows in the tab that already shows it, else in a new tab beside the
    /// active one, so the tab in use is left as it was; that tab becomes the one in use, or
    /// waits beside it, as `opening` says. Refused, with no tab added, when `go_to_path`
    /// refuses it. An open that waits leaves what is selected in the tree as the person left
    /// it, so a key such as ⌘⌫ acts on what they chose and not on what another program opened.
    pub fn open_from_outside(
        &mut self,
        path: &std::path::Path,
        opening: Opening,
    ) -> DriveResult<()> {
        let chosen = self.chosen.clone();
        let opened = self.open_outside(path, opening);
        if opening == Opening::Behind {
            self.chosen = chosen;
            self.revision += 1;
        }
        // The person may be at another computer, or not come back before this one restarts.
        self.keep_changed_tabs();
        opened
    }

    /// Opens `path` as `open_from_outside` says, choosing in the tree what it opens.
    fn open_outside(&mut self, path: &std::path::Path, opening: Opening) -> DriveResult<()> {
        if crate::workspace::lists_as_folder(path) {
            return self.go_to_path(path);
        }
        if let Some(index) = self.tab_showing(path) {
            self.open_again(index, opening);
            return Ok(());
        }
        if opening == Opening::Front {
            self.saw_tab_in_use();
        }
        // What opens from Home takes a tab of its own.
        let before = (self.active, self.at_home, self.from_home);
        self.at_home = true;
        let opened = self.go_to_path(path);
        // A file the window can't show is not handed on to its application: another program
        // sent it here, and when Northroom is that application it would come straight back and
        // open one more tab each time. It stays in the tree, its folders open, and takes no
        // tab.
        let handed_on = self.elsewhere.take().is_some();
        let shown = opened.is_ok() && !handed_on && !self.at_home;
        let opened_at = self.active;
        if !shown || opening == Opening::Behind {
            (self.active, self.at_home, self.from_home) = before;
            self.revision += 1;
            self.choose_opened();
        } else {
            self.from_home = before.1;
        }
        if shown && opening == Opening::Behind {
            self.mark_unseen(opened_at);
        }
        opened
    }

    /// Tab `index`, which was there, was opened now: it becomes the one in use or waits, as
    /// `opening` says.
    fn open_again(&mut self, index: usize, opening: Opening) {
        let now = self.opened_now(self.tabs[index].opened_at);
        self.tabs[index].opened_at = now;
        self.revision += 1;
        match opening {
            Opening::Front => self.select_tab(index),
            Opening::Behind => self.mark_unseen(index),
        }
    }

    /// Marks tab `index` as not yet seen. The one in use is marked too, which shows on the person's
    /// other computers alone (`tab_unseen`): they may be at one of those.
    fn mark_unseen(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.unseen = true;
            self.revision += 1;
        }
    }

    /// Whether tab `index` holds a file another program opened that the person has not been to
    /// yet. Its tab shows a dot until they go to it; the one in use shows none.
    pub fn tab_unseen(&self, index: usize) -> bool {
        self.active_tab() != Some(index) && self.tabs.get(index).is_some_and(|tab| tab.unseen)
    }

    /// Whether a tab shows the file at `path`.
    pub(crate) fn shows(&mut self, path: &std::path::Path) -> bool {
        self.tab_showing(path).is_some()
    }

    /// The tab that shows the file at `path`.
    fn tab_showing(&mut self, path: &std::path::Path) -> Option<usize> {
        let id = self.workspace.id_at(path).ok()?;
        self.tabs
            .iter()
            .position(|tab| tab.opened.as_ref().is_some_and(|opened| opened.id == id))
    }

    /// Opens the film or video `id` as `open_in_folder` does and starts it playing. Used by the
    /// play button on its card.
    pub fn play_in_folder(&mut self, id: &str) -> DriveResult<()> {
        self.open_in_folder(id)?;
        if let Some(opened) = self
            .tab_mut()
            .opened
            .as_mut()
            .filter(|opened| opened.id == id)
        {
            opened.starts_playing = true;
        }
        Ok(())
    }

    /// Whether the open file's view should start playing as it opens. Asking clears the flag, so
    /// playback starts once.
    pub fn take_starts_playing(&mut self) -> bool {
        self.tab_mut()
            .opened
            .as_mut()
            .is_some_and(|opened| std::mem::take(&mut opened.starts_playing))
    }

    /// The path of the file `id`, of `kind`, when it opens in its own application rather than
    /// being shown: a plain file that `workspace::read_file` reads as nothing else
    /// (`FileRead::External`).
    fn opens_elsewhere(&mut self, kind: EntryKind, id: &str) -> Option<std::path::PathBuf> {
        if kind != EntryKind::File {
            return None;
        }
        let path = self.workspace.path_of(id).ok()?;
        // What a file still on its way from another computer is can't be told yet: its tab
        // shows it is coming, and then what it is.
        if self.computer.is_some() && crate::remote::app::awaited(&path).is_some() {
            return None;
        }
        (crate::workspace::read_file(&path) == crate::workspace::FileRead::External).then_some(path)
    }

    /// Opens the file the active tab shows in its own application, as a double click on its row
    /// does (`open_in`), when the window shows nothing of it but its details: the press of the
    /// button under them.
    pub fn open_shown_elsewhere(&mut self) {
        let Some(opened) = self.opened() else {
            return;
        };
        let (kind, id) = (opened.kind, opened.id.clone());
        self.elsewhere = self.opens_elsewhere(kind, &id);
    }

    /// The file last opened that goes to its own application, once: its path.
    pub fn take_opened_elsewhere(&mut self) -> Option<std::path::PathBuf> {
        self.elsewhere.take()
    }

    /// Forward returns to what Back went back from, in a web page first. It is unavailable in
    /// Settings.
    pub fn can_go_forward(&self) -> bool {
        self.tab_can_go_forward()
            || (!self.tab().settings && web::can_step(self.tab(), WebAsk::Forward))
    }

    /// Whether the tab showed something after this (`tab_can_go_back`).
    pub fn tab_can_go_forward(&self) -> bool {
        let tab = self.tab();
        !tab.settings && !tab.future.is_empty()
    }

    /// Back by its keys (⌘[), as a browser's: the page before in the web page the tab shows,
    /// then what the tab showed before it.
    pub fn go_back(&mut self) {
        if !self.web_steps(WebAsk::Back) {
            self.tab_back();
        }
    }

    /// Shows what the tab showed before this. A file or session that has gone since is
    /// skipped.
    pub fn tab_back(&mut self) {
        while let Some(before) = self.tab_mut().past.pop() {
            if !self.still_there_of(&before) {
                continue;
            }
            let tab = self.tab_mut();
            if let Some(current) = tab.opened.replace(before) {
                tab.future.insert(0, current);
            }
            self.revision += 1;
            self.choose_opened();
            break;
        }
    }

    /// Shows what Back went back from. A file or session that has gone since is skipped.
    pub fn go_forward(&mut self) {
        if !self.web_steps(WebAsk::Forward) {
            self.tab_forward();
        }
    }

    /// Shows what the tab showed after this (`tab_back`).
    pub fn tab_forward(&mut self) {
        while !self.tab().settings && !self.tab().future.is_empty() {
            let after = self.tab_mut().future.remove(0);
            if !self.still_there_of(&after) {
                continue;
            }
            let tab = self.tab_mut();
            if let Some(current) = tab.opened.replace(after) {
                tab.past.push(current);
            }
            self.revision += 1;
            self.choose_opened();
            break;
        }
    }

    /// How many tabs are open.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// The active tab's place among the tabs; `None` while Home shows.
    pub fn active_tab(&self) -> Option<usize> {
        (!self.at_home).then_some(self.active)
    }

    /// Which tab the active one is: another id when another tab becomes active, the same
    /// when a tab beside it closes and it only moves along the row. Home has one of its own.
    pub fn active_tab_id(&self) -> TabId {
        self.tab().id
    }

    /// How far down the active tab's file was scrolled when it was last shown, in points; 0 for
    /// one not scrolled yet. Its view opens there (`keep_opened_scroll`).
    pub fn opened_scroll(&self) -> f64 {
        self.tab()
            .opened
            .as_ref()
            .map_or(0.0, |opened| opened.scroll)
    }

    /// Keeps how far down the active tab's file is scrolled as its view moves, so the tab
    /// shows it there again after another tab, Back or the next launch. What the
    /// window shows does not change: no revision.
    pub fn keep_opened_scroll(&mut self, offset: f64) {
        if let Some(opened) = self.tab_mut().opened.as_mut() {
            opened.scroll = if offset.is_finite() {
                offset.max(0.0)
            } else {
                0.0
            };
        }
    }

    /// The file or session a tab shows. The tab is named and marked for it, so a tab says what
    /// is being worked in.
    fn tab_file(&self, index: usize) -> Option<&Opened> {
        self.tabs.get(index)?.opened.as_ref()
    }

    /// The id of the drive's file tab `index` shows, for its menu to send: `None` for a session
    /// or a web tab, which no file is, and for a file that has gone.
    pub(crate) fn tab_drive_file(&mut self, index: usize) -> Option<String> {
        let opened = self.tab_file(index)?;
        if matches!(opened.kind, EntryKind::Terminal | EntryKind::Web) {
            return None;
        }
        let id = opened.id.clone();
        self.workspace.path_of(&id).ok()?;
        Some(id)
    }

    /// What a tab holds, for its glyph: 0 nothing yet, 3 a file or a web page, 5 a terminal, 7
    /// Settings.
    pub fn tab_kind(&self, index: usize) -> u32 {
        if self.tabs.get(index).is_some_and(|tab| tab.settings) {
            return 7;
        }
        match self.tab_file(index) {
            Some(opened) if opened.kind == EntryKind::Terminal => 5,
            Some(_) => 3,
            None => 0,
        }
    }

    /// The terminal file tab `index` shows (`tab_file`), for the mark and the activity its tab
    /// shows; `None` when the tab holds anything else.
    pub fn tab_terminal(&self, index: usize) -> Option<&Opened> {
        self.tab_file(index)
            .filter(|opened| opened.kind == EntryKind::Terminal)
    }

    /// Selects the tab that shows the file or session `id`, so a thing is never open in two
    /// tabs because it was asked for twice. False when no tab shows it.
    fn select_tab_of(&mut self, id: &str) -> bool {
        let shows = |tab: &Tab| tab.opened.as_ref().is_some_and(|opened| opened.id == id);
        let shown = self.tabs.iter().position(shows);
        if let Some(tab) = shown {
            self.select_tab(tab);
        }
        shown.is_some()
    }

    /// Brings the file or session `id` to the front from anywhere in the drive. Selects the tab
    /// that shows it, or opens a new tab showing it, leaving the current tab as it was.
    /// A folder, or a file that has gone, opens no tab.
    pub fn show_in_tab(&mut self, id: &str) {
        if self.select_tab_of(id) {
            return;
        }
        if self.sessions.get(id).is_none() && self.opened_of(id).is_none() {
            return;
        }
        let tab = self.new_tab();
        self.add_tab(tab);
        self.show_id(id)
    }

    /// The open session `id`.
    pub fn session(&self, id: &str) -> Option<&crate::sessions::open::Session> {
        self.sessions.get(id)
    }

    /// Every open session, oldest first.
    pub fn sessions(&self) -> &[crate::sessions::open::Session] {
        self.sessions.all()
    }

    /// Keeps the open sessions for the next launch. A failure to write is only reported: the
    /// sessions stay open for this run.
    fn keep_sessions(&self) {
        if let Err(error) = self.sessions.keep(self.workspace.metadata_directory()) {
            eprintln!("the open sessions were not kept: {error}");
        }
    }

    /// Ends the session `id`: it leaves the list of open sessions, and the tabs that show it
    /// close (`close_tabs_of`).
    pub fn end_session(&mut self, id: &str) {
        if self.sessions.end(id) {
            self.keep_sessions();
        }
        self.close_tabs_of(id);
    }

    /// Shows the session `id`, as its row in the sessions list or a new session does: in the
    /// tab that already shows it, else beside the sidebar in the active tab, in place of what
    /// that showed. From Settings it takes a
    /// tab of its own (`show_in_tab`).
    pub fn show_session(&mut self, id: &str) {
        if self.select_tab_of(id) {
            return;
        }
        if self.tab().settings {
            return self.show_in_tab(id);
        }
        self.open_session(id);
    }

    /// Shows the session `id` in the active tab. One that has ended leaves the tab as it is.
    fn open_session(&mut self, id: &str) {
        if let Some(opened) = self.session_opened(id) {
            self.show_opened(opened);
        }
    }

    /// The session `id` as a tab shows it. `None` when it has ended.
    fn session_opened(&self, id: &str) -> Option<Opened> {
        Some(Opened {
            id: id.to_owned(),
            kind: EntryKind::Terminal,
            title: self.sessions.get(id)?.title.clone(),
            together: Vec::new(),
            starts_playing: false,
            scroll: 0.0,
            web: None,
        })
    }

    /// The glyph a tab shows before its name: what it holds, the same in the active tab as in
    /// the others.
    pub fn tab_glyph(&self, index: usize) -> crate::list::Glyph {
        use crate::list::Glyph;
        let file = self.tab_file(index);
        let page = file.is_some_and(|opened| opened.kind == EntryKind::Page);
        if file.is_some_and(|opened| opened.kind == EntryKind::Web) {
            return Glyph::Globe;
        }
        if self.tab_kind(index) == 3 {
            if let Some(icon) = file.and_then(|opened| self.workspace.icon(&opened.id, false)) {
                return icon;
            }
        }
        match self.tab_kind(index) {
            5 => Glyph::TerminalWindow,
            7 => Glyph::Gear,
            _ if page => Glyph::FileText,
            _ => Glyph::File,
        }
    }

    /// The name of the file or session a tab shows (`tab_file`); none for Settings, which the
    /// title bar names.
    pub fn tab_title(&self, index: usize) -> String {
        self.tab_file(index)
            .map_or_else(String::new, |opened| opened.title.clone())
    }

    /// Whether the active tab is the Settings tab.
    pub fn active_settings(&self) -> bool {
        self.tab().settings
    }

    /// Selects the Settings tab, or opens it beside the active tab and makes it active.
    pub fn open_settings_tab(&mut self) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.settings) {
            self.select_tab(index);
            return;
        }
        let mut tab = self.new_tab();
        tab.settings = true;
        self.add_tab(tab);
    }

    /// Whether Home shows: no tab is in use.
    pub fn at_home(&self) -> bool {
        self.at_home
    }

    /// Shows Home. The tabs stay as they are, and the one used last is where new ones open beside.
    pub fn open_home(&mut self) {
        self.saw_tab_in_use();
        if !std::mem::replace(&mut self.at_home, true) {
            self.revision += 1;
            self.choose_opened();
        }
    }

    /// Takes the tabs that show nothing out of the row: their files have gone. Home shows when
    /// the active one is among them.
    fn drop_empty_tabs(&mut self) {
        for index in (0..self.tabs.len()).rev() {
            if self.tabs[index].shows_something() {
                continue;
            }
            self.tabs.remove(index);
            self.at_home |= index == self.active;
            if index <= self.active {
                self.active = self.active.saturating_sub(1);
            }
            self.revision += 1;
        }
    }

    /// Makes the tab at `index` the active one, which the person has then seen.
    pub fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() && self.active_tab() != Some(index) {
            self.saw_tab_in_use();
            self.go_to_tab(index);
            self.tab_mut().unseen = false;
            self.revision += 1;
            self.choose_opened();
        }
    }

    /// Moves the tab at `from` to `to` among the tabs, as a tab carried along the title bar
    /// settles; the active tab stays active wherever it now is.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        let count = self.tabs.len();
        if from >= count || to >= count || from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = match self.active {
            active if active == from => to,
            active if from < active && active <= to => active - 1,
            active if to <= active && active < from => active + 1,
            active => active,
        };
        self.revision += 1;
    }

    /// The terminal files filling tab `index`: the one open, or each opened together.
    pub fn tab_terminal_ids(&self, index: usize) -> Vec<String> {
        let Some(opened) = self.tabs.get(index).and_then(|tab| tab.opened.as_ref()) else {
            return Vec::new();
        };
        if opened.kind != EntryKind::Terminal {
            return Vec::new();
        }
        if opened.together.is_empty() {
            return vec![opened.id.clone()];
        }
        opened.together.iter().map(|(id, _)| id.clone()).collect()
    }

    /// Whether the person is in the live page `page`, so it may open something: a widget on Home
    /// while they are not being moved, or the page the active tab shows.
    fn is_in_page(&mut self, page: &std::path::Path, shown: PageIn) -> bool {
        match (shown, self.opened().map(|opened| opened.id.clone())) {
            (PageIn::Widget, _) => self.at_home && self.widgets_show() && !self.widgets_edited(),
            (PageIn::Tab, Some(id)) => self.workspace.path_of(&id).is_ok_and(|path| path == page),
            (PageIn::Tab, None) => false,
        }
    }

    /// Whether a press in the live page `page` may open the website `named`
    /// (`window.__nr.open`). Only a widget may, as on the phone: the address can carry what the
    /// page read, so this is for the pages the person chose to keep.
    pub fn site_from_page(&mut self, page: &std::path::Path, named: &str, shown: PageIn) -> bool {
        shown == PageIn::Widget && crate::web::is_site(named) && self.is_in_page(page, shown)
    }

    /// Opens the file a live page names (`window.__nr.open`) in a tab in front: a press in the
    /// page asked for it. `named` is a path from the page's folder, or from the drive's top when
    /// it starts with a slash. False when the person is not in the page, or the drive has no such
    /// file the window can show.
    pub fn open_from_page(&mut self, page: &std::path::Path, named: &str, shown: PageIn) -> bool {
        let asks = self.is_in_page(page, shown);
        let path = match named.strip_prefix('/') {
            Some(from_top) => self
                .workspace
                .require_directory(&Location::ROOT)
                .ok()
                .map(|top| top.join(from_top)),
            None => page.parent().map(|folder| folder.join(named)),
        };
        // `..` is taken out by the disk, so the drive sees the file's one true path.
        let Some(path) = path.and_then(|path| path.canonicalize().ok()) else {
            return false;
        };
        // A document that is a folder on disk opens as the tree opens it.
        let is_file = path.is_file() || crate::workspace::is_package_folder(&path);
        asks && is_file
            && self.open_from_outside(&path, Opening::Front).is_ok()
            && self.tab_showing(&path).is_some()
    }

    /// Closes every tab that shows the session `id`, alone or beside other terminals, as
    /// ending it does. With none left, Home shows.
    pub fn close_tabs_of(&mut self, id: &str) {
        let shows = |tab: &Tab| {
            tab.opened.as_ref().is_some_and(|opened| {
                opened.id == id || opened.together.iter().any(|(each, _)| each == id)
            })
        };
        for index in (0..self.tabs.len()).rev() {
            if !shows(&self.tabs[index]) {
                continue;
            }
            self.close_tab(index);
        }
    }

    /// Whether a closed tab is there to reopen.
    pub fn can_reopen_closed_tab(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Reopens the last closed tab in its old position showing what it showed, and makes it
    /// active. A terminal comes back live, since closing its tab never ends its session. One
    /// whose file is gone is passed over for the one closed before it.
    pub fn reopen_closed_tab(&mut self) {
        self.saw_tab_in_use();
        let before = (self.active, self.at_home, self.from_home);
        while let Some(closed) = self.closed.pop() {
            self.place_tab(closed);
            if self.tab().shows_something() {
                return;
            }
            self.tabs.remove(self.active);
            (self.active, self.at_home, self.from_home) = before;
            self.choose_opened();
        }
    }

    /// Opens `closed` again at its place among the tabs, showing what it showed, and makes it
    /// active. If the file is gone the tab shows nothing.
    fn place_tab(&mut self, closed: ClosedTab) {
        let mut tab = self.new_tab();
        tab.settings = closed.settings;
        let at = closed.at.min(self.tabs.len());
        self.tabs.insert(at, tab);
        self.go_to_tab(at);
        self.revision += 1;
        self.choose_opened();
        if let Some(address) = closed.web.filter(|_| !closed.settings) {
            let opened = self.web_tab(address);
            self.show_opened(opened);
        } else if let Some(id) = closed.opened.filter(|_| !closed.settings) {
            self.show_id(&id);
            if let Some(opened) = self
                .tab_mut()
                .opened
                .as_mut()
                .filter(|shown| shown.id == id)
            {
                opened.scroll = closed.scroll;
            }
        }
    }

    /// Closes a tab. Closing the active one goes back to Home when the person came to it from
    /// there, else to its neighbour, and closing the last shows Home. It is kept for Reopen
    /// Closed Tab.
    pub fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.take_tab_out(index);
        if self.closed.len() == CLOSED_TABS_KEPT {
            self.closed.remove(0);
        }
        self.closed.push(ClosedTab {
            at: index,
            scroll: tab.opened.as_ref().map_or(0.0, |opened| opened.scroll),
            web: tab.opened.as_ref().and_then(web::kept_address),
            opened: tab.opened.map(|opened| opened.id),
            settings: tab.settings,
        });
    }

    /// Takes the tab at `index` out of the row, as `close_tab` says, and returns it.
    fn take_tab_out(&mut self, index: usize) -> Tab {
        let was_active = self.active_tab() == Some(index);
        let tab = self.tabs.remove(index);
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.at_home |= self.tabs.is_empty() || (was_active && self.from_home);
        self.tab_mut().unseen = false;
        self.revision += 1;
        self.choose_opened();
        self.forget_closed();
        tab
    }

    /// Lets go of the document last read when no tab shows it any more.
    fn forget_closed(&mut self) {
        if self.is_done_with(crate::deck::ffi::last_read().as_deref()) {
            crate::deck::ffi::forget_read();
        }
    }

    /// Whether no tab shows the document at `read`.
    fn is_done_with(&mut self, read: Option<&std::path::Path>) -> bool {
        read.is_some_and(|path| !self.shows(path))
    }

    /// The drive itself.
    pub fn workspace(&mut self) -> &mut Workspace {
        &mut self.workspace
    }

    /// What the active tab shows beside the sidebar.
    pub fn opened(&self) -> Option<&Opened> {
        self.tab().opened.as_ref()
    }

    /// A number that goes up whenever what the window shows of the drive changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The folders the tree lists, for watching: the drive's own and each one open in place.
    pub fn directories(&mut self) -> Vec<std::path::PathBuf> {
        let open = self.expanded.iter().map(|id| Location {
            folder_id: Some(id.clone()),
        });
        let locations: Vec<Location> = [Location::ROOT].into_iter().chain(open).collect();
        let mut watched: Vec<std::path::PathBuf> = locations
            .iter()
            .filter_map(|location| self.workspace.require_directory(location).ok())
            .collect();
        watched.dedup();
        watched
    }

    /// The folder the tree's commands act in: the folder opened in place that a right click or
    /// a rename last named (`context_rows`, `rename_row`), else the drive's own.
    pub fn command_folder(&self) -> Location {
        self.scope.clone().unwrap_or(Location::ROOT)
    }

    /// Makes a folder named "New folder" in `language` ("New folder 2"… when taken) in the
    /// folder the tree's commands act in, as Finder's New Folder does. It is listed and
    /// selected at once, ready to rename in place. Returns its id.
    pub fn create_folder(&mut self, language: &str) -> DriveResult<String> {
        let location = self.command_folder();
        let title = crate::strings::text(language, crate::strings::key::DIALOG_NEW_FOLDER_NAME);
        let id = self.workspace.create_numbered_folder(&location, title)?;
        self.refresh_and_select(&location, &id)?;
        Ok(id)
    }

    /// Lists the tree again with `id` newly made in `folder`, which opens in place so its row
    /// shows, selected alone. A page shows beside the sidebar at once.
    fn refresh_and_select(&mut self, folder: &Location, id: &str) -> DriveResult<()> {
        self.refresh()?;
        self.expanded.extend(folder.folder_id.clone());
        match self.workspace.entry_in(folder, id)? {
            Some(entry) if !entry.kind.holds_files() => self.show_opened(Opened::of(entry)),
            _ => {
                self.chosen = Chosen {
                    ids: vec![id.to_owned()],
                    anchor: Some(id.to_owned()),
                    focus: Some(id.to_owned()),
                };
            }
        }
        Ok(())
    }

    /// Makes an empty page named "Untitled" in `language` ("Untitled 2"… when taken) in the
    /// folder the tree's commands act in, listed, selected and shown, ready to be named in its
    /// title (`page::editor::Editor::name`). The file gets the `.md` extension people never
    /// type. Returns its id.
    pub fn create_page(&mut self, language: &str) -> DriveResult<String> {
        let location = self.command_folder();
        let title = crate::strings::text(language, crate::strings::key::DIALOG_NEW_PAGE_NAME);
        let id = self
            .workspace
            .create_file(&location, &format!("{title}.md"), b"")?;
        self.refresh_and_select(&location, &id)?;
        Ok(id)
    }

    /// Opens a session in the folder at `location`, called by the terminal word in `language`
    /// until it has a task or an agent. Nothing is written into the folder. Returns its id.
    fn open_session_at(&mut self, location: &Location, language: &str) -> DriveResult<String> {
        let folder = self.workspace.require_directory(location)?;
        let title = crate::strings::text(language, crate::strings::key::TERMINAL_SHELL_LABEL);
        let id = self.sessions.start(folder, title).id.clone();
        self.keep_sessions();
        self.revision += 1;
        Ok(id)
    }

    /// Opens a session in the folder at `location` that no tab here shows yet (one a paired
    /// device starts). Returns its id.
    pub fn start_unshown_terminal(
        &mut self,
        location: &Location,
        language: &str,
    ) -> DriveResult<String> {
        self.open_session_at(location, language)
    }

    /// Opens a session in the folder worked in (`worked_in`) and shows it, ready to type into.
    /// Returns its id.
    pub fn start_terminal(&mut self, language: &str) -> DriveResult<String> {
        let location = self.worked_in();
        self.start_terminal_in(&location, language)
    }

    /// Makes the tree's commands act in the folder a new session starts in (`worked_in`): a
    /// command chosen in the menu bar's File menu has no clicked row to name its folder.
    pub fn act_where_worked(&mut self) {
        self.scope = Some(self.worked_in());
    }

    /// The folder a new session starts in: the folder selected alone in the tree, else the
    /// folder the selected files share, else the drive's own.
    pub fn worked_in(&self) -> Location {
        let selected = self.selection().rows;
        let alone = match selected[..] {
            [row] => self.shown.get(row).filter(|shown| shown.holds_files),
            _ => None,
        };
        match alone {
            Some(folder) => Location {
                folder_id: Some(folder.key.clone()),
            },
            None => list_scope(&self.shown, &selected).unwrap_or(Location::ROOT),
        }
    }

    /// Opens a session in the folder at `location` and shows it (`show_session`). Returns its
    /// id.
    pub fn start_terminal_in(
        &mut self,
        location: &Location,
        language: &str,
    ) -> DriveResult<String> {
        let id = self.open_session_at(location, language)?;
        self.show_session(&id);
        Ok(id)
    }

    /// Starts a session inside the folder with `id` (`start_terminal_in`), for the folder's
    /// own menu.
    pub fn start_terminal_inside(&mut self, id: &str, language: &str) -> DriveResult<String> {
        let inside = Location {
            folder_id: Some(id.to_owned()),
        };
        self.start_terminal_in(&inside, language)
    }

    /// Shows `far`, a session of the computer this drive is of, called `title` until it says more,
    /// as one of this computer's own is shown (`show_session`).
    pub fn show_far_session(&mut self, far: &crate::terminal::launch::Elsewhere, title: &str) {
        self.list_far_session(far, title);
        self.show_session(&far.id());
    }

    /// Has `far` among the sessions open here, called `title` until it says more, and shows
    /// nothing.
    pub fn list_far_session(&mut self, far: &crate::terminal::launch::Elsewhere, title: &str) {
        let top = self.workspace.root().to_owned();
        if self.sessions.list_far(top, far, title) {
            self.keep_sessions();
        }
    }

    /// The files the tabs show, and Home's widgets.
    pub fn open_files(&mut self) -> Vec<PathBuf> {
        let opened = self.tabs.iter().filter_map(|tab| tab.opened.as_ref());
        let ids: Vec<String> = opened.map(|opened| opened.id.clone()).collect();
        let path = |id: &String| self.workspace.path_of(id).ok();
        let mut files: Vec<PathBuf> = ids.iter().filter_map(path).collect();
        files.extend(self.widgets().iter().map(|widget| widget.path.clone()));
        files
    }

    /// Where a session started in this drive starts, when it is another computer's: that
    /// computer's key, and the folder at `location`.
    pub fn starts_there(&mut self, location: &Location) -> Option<(String, PathBuf)> {
        let key = self.computer.clone()?;
        let folder = self.workspace.require_directory(location).ok()?;
        Some((key, folder))
    }

    /// Copies files and folders from anywhere on the computer into the folder at `location`.
    /// A file already in that folder is skipped, as
    /// Finder does, so dragging the drive's files out and back onto their folder copies nothing.
    pub fn import(&mut self, location: &Location, sources: &[PathBuf]) -> DriveResult<()> {
        let elsewhere: Vec<PathBuf> = sources
            .iter()
            .filter(|source| {
                source.parent().is_none_or(|parent| {
                    // A folder outside the drive is not this one.
                    self.workspace.location_at(parent).ok().as_ref() != Some(location)
                })
            })
            .cloned()
            .collect();
        if elsewhere.is_empty() {
            return Ok(());
        }
        self.copy_in(location, &elsewhere)
    }

    /// Copies files and folders dropped from another app into the folder a paste goes to
    /// (`paste_folder`), as `import` does.
    pub fn import_dropped(&mut self, sources: &[PathBuf]) -> DriveResult<()> {
        let location = self.paste_folder();
        self.import(&location, sources)
    }

    /// Copies the files `sources` into the folder a paste goes to (`paste_folder`).
    pub fn paste(&mut self, sources: &[PathBuf]) -> DriveResult<()> {
        let location = self.paste_folder();
        self.copy_in(&location, sources)
    }

    /// Copies `sources` into the folder at `location` (`Workspace::copy_in`), keeps the copies
    /// as one change to undo, and lists the tree again.
    pub(crate) fn copy_in(&mut self, location: &Location, sources: &[PathBuf]) -> DriveResult<()> {
        let copied = self.workspace.copy_in(location, sources);
        if let Ok(ids) = &copied {
            let steps = self
                .paths_now(ids)
                .into_iter()
                .map(|(_, path)| Step::Made { path })
                .collect();
            self.history.record(steps);
        }
        // Files copied before a failure are in the folder and show.
        self.refresh()?;
        copied.map(|_| ())
    }

    /// Copies each of the files `ids` beside itself, numbered ("stem 2.ext"), as Duplicate
    /// does, and keeps the copies as one change to undo.
    pub fn duplicate(&mut self, ids: &[String]) -> DriveResult<()> {
        let mut made = Vec::new();
        let mut outcome = Ok(());
        for (_, path) in self.paths_now(ids) {
            let copied = path
                .parent()
                .map_or(Ok(Location::ROOT), |parent| {
                    self.workspace.location_at(parent)
                })
                .and_then(|location| {
                    self.workspace
                        .copy_in(&location, std::slice::from_ref(&path))
                });
            match copied {
                Ok(ids) => made.extend(ids),
                Err(error) => {
                    outcome = Err(error);
                    break;
                }
            }
        }
        let steps = self
            .paths_now(&made)
            .into_iter()
            .map(|(_, path)| Step::Made { path })
            .collect();
        self.history.record(steps);
        self.refresh()?;
        outcome
    }

    /// Moves the files `ids` to the trash and records one undoable change for those whose trash
    /// location is known. Files the trash gave no location for cannot be restored.
    pub fn trash(&mut self, ids: &[String]) -> DriveResult<()> {
        let mut steps = Vec::new();
        let mut outcome = Ok(());
        for id in ids {
            let trashed = self.workspace.path_of(id).and_then(|path| {
                let trashed = self.workspace.trash_path(&path)?;
                Ok((path, trashed))
            });
            match trashed {
                Ok((
                    path,
                    Trashed {
                        landed: Some(landed),
                        kept,
                    },
                )) => steps.push(Step::Trashed { path, landed, kept }),
                Ok((_, Trashed { landed: None, .. })) => {}
                Err(error) => {
                    outcome = Err(error);
                    break;
                }
            }
        }
        self.history.record(steps);
        self.refresh()?;
        outcome
    }

    /// The archive Compress writes of the files `ids`: beside the first, named in `language`.
    /// Refused where that folder takes no new file; `None` when none of the files is there.
    pub fn plan_compress(
        &mut self,
        ids: &[String],
        language: &str,
    ) -> DriveResult<Option<Compress>> {
        let sources = self
            .paths_now(ids)
            .into_iter()
            .map(|(_, path)| path)
            .collect();
        self.plan_archive(sources, language)
    }

    /// As `plan_compress`, of the files at `sources`.
    pub fn plan_archive(
        &mut self,
        sources: Vec<PathBuf>,
        language: &str,
    ) -> DriveResult<Option<Compress>> {
        let Some(plan) = Compress::of(sources, language) else {
            return Ok(None);
        };
        match self.workspace.refusal_in(&plan.directory) {
            Some(protection) => Err(DriveError::Refused(Message::new(protection.words()))),
            None => Ok(Some(plan)),
        }
    }

    /// Records the archive Compress wrote at `archive` as an undoable change (undo trashes it)
    /// when it is in this drive, then relists. The drive may have changed during the write.
    pub fn record_made(&mut self, archive: PathBuf) -> DriveResult<()> {
        if archive.starts_with(self.workspace.root()) {
            self.history.record(vec![Step::Made { path: archive }]);
        }
        self.refresh()
    }

    /// Takes the newest drive change made here back and lists the tree again. `None` when
    /// there is none.
    pub fn undo(&mut self) -> Option<DriveResult<()>> {
        let outcome = self.history.undo(&mut self.workspace)?;
        Some(self.refresh().and(outcome))
    }

    /// Does the drive change last undone again and lists the tree again. `None` when there
    /// is none.
    pub fn redo(&mut self) -> Option<DriveResult<()>> {
        let outcome = self.history.redo(&mut self.workspace)?;
        Some(self.refresh().and(outcome))
    }

    /// Where each of the files `ids` is now, by id; one that has gone is left out.
    fn paths_now(&mut self, ids: &[String]) -> Vec<(String, PathBuf)> {
        ids.iter()
            .filter_map(|id| Some((id.clone(), self.workspace.path_of(id).ok()?)))
            .collect()
    }

    /// Keeps as one change to undo the moves of the files that were at `before` and are
    /// somewhere else now.
    fn record_moves(&mut self, before: Vec<(String, PathBuf)>) {
        let steps = before
            .into_iter()
            .filter_map(|(id, from)| {
                let to = self.workspace.path_of(&id).ok()?;
                (to != from).then_some(Step::Moved { from, to })
            })
            .collect();
        self.history.record(steps);
    }

    /// The files selected in the tree, by id.
    pub fn selected_ids(&self) -> Vec<String> {
        let rows = self.selection().rows;
        rows.iter()
            .filter_map(|&row| self.shown.get(row))
            .filter(|shown| !shown.placeholder)
            .map(|shown| shown.key.clone())
            .collect()
    }

    /// The folder a paste copies into: the folder the selected files are in when they share
    /// one opened in place, else the drive's own.
    pub(crate) fn paste_folder(&self) -> Location {
        let selected = self.selection().rows;
        list_scope(&self.shown, &selected).unwrap_or(Location::ROOT)
    }

    /// The file `id` as its folder lists it, with that folder. `None` when it has gone or its
    /// folder does not list it (a hidden file).
    fn listed(&mut self, id: &str) -> Option<(Location, Entry)> {
        let folder = self.workspace.place_of(id).ok()?.folder;
        let entry = self.workspace.entry_in(&folder, id).ok()??;
        Some((folder, entry))
    }

    /// Renames the file `id` as typed (`renamed_title`). One that has gone is left alone.
    pub fn rename_id(&mut self, id: &str, typed: &str) -> DriveResult<()> {
        let Some((location, current)) = self.listed(id) else {
            return Ok(());
        };
        let Some(title) = renamed_title(&current.title, typed) else {
            return Ok(());
        };
        let before = self.paths_now(&[id.to_owned()]);
        let outcome = self.workspace.rename(&location, id, title);
        self.record_moves(before);
        outcome?;
        self.refresh()
    }

    /// The files `ids` as their folders list them, in the order of `ids`; one that has gone is
    /// left out.
    pub fn entries_of(&mut self, ids: &[String]) -> Vec<Entry> {
        ids.iter()
            .filter_map(|id| self.listed(id).map(|(_, entry)| entry))
            .collect()
    }

    /// The tree's rows named by `ids` as a drop reads them, and the row with `target`'s id.
    fn list_drag_rows(
        &mut self,
        ids: &[String],
        target: Option<&str>,
    ) -> (
        Vec<crate::list::moves::Row>,
        Option<crate::list::moves::Row>,
    ) {
        let named: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut inside: Vec<String> = Vec::new();
        let mut dragged = Vec::new();
        let mut found = None;
        for row in self.list_rows() {
            inside.truncate(row.depth as usize);
            if row.placeholder.is_some() {
                continue;
            }
            let read = crate::list::moves::Row {
                id: row.entry.id.clone(),
                parent: row.parent.folder_id.clone(),
                inside: inside.clone(),
                folder: row.entry.kind == EntryKind::Folder,
            };
            if row.expanded {
                inside.push(row.entry.id.clone());
            }
            if Some(read.id.as_str()) == target {
                found = Some(read.clone());
            }
            if named.contains(read.id.as_str()) {
                dragged.push(read);
            }
        }
        (dragged, found)
    }

    /// Whether a drop of the tree's rows `ids` on the folder row `target` (`None`: the tree's
    /// empty space, which is the drive's own folder) would move anything (`list::moves`).
    pub fn list_drop_takes(&mut self, ids: &[String], target: Option<&str>) -> bool {
        let (dragged, found) = self.list_drag_rows(ids, target);
        match (target, found) {
            (Some(_), Some(row)) => crate::list::moves::takes(&dragged, &row),
            (None, _) => !crate::list::moves::plan(&dragged, None).is_empty(),
            _ => false,
        }
    }

    /// Drops the tree's rows `ids` on the folder row `target`, or on the tree's empty space:
    /// each moves from the folder it is in, rows opened inside other folders included.
    pub fn list_drop(&mut self, ids: &[String], target: Option<&str>) -> DriveResult<()> {
        if !self.list_drop_takes(ids, target) {
            return Ok(());
        }
        let destination = Location {
            folder_id: target.map(str::to_owned),
        };
        let (dragged, _) = self.list_drag_rows(ids, target);
        let moves = crate::list::moves::plan(&dragged, target);
        let moving: Vec<String> = moves
            .iter()
            .flat_map(|planned| planned.ids.iter().cloned())
            .collect();
        let before = self.paths_now(&moving);
        let outcome = moves.iter().try_for_each(|planned| {
            let source = Location {
                folder_id: planned.source.clone(),
            };
            self.workspace
                .move_items(&source, &planned.ids, &destination)
        });
        self.record_moves(before);
        self.refresh()?;
        outcome
    }

    /// Whether what the active tab shows has the whole window: the sidebar is put away.
    pub fn opened_fills_tab(&self) -> bool {
        self.sidebar_hidden && self.tab().opened.is_some()
    }

    /// The rows the tree now shows, as handed to the shell. Selection of rows that are gone is
    /// dropped, as is selection of placeholder rows, which a relisting never keeps.
    pub fn show_list(&mut self, rows: &[ListRow]) {
        self.shown = rows.iter().map(ListShown::of).collect();
        let files: std::collections::HashSet<&str> = self
            .shown
            .iter()
            .filter(|row| !row.placeholder)
            .map(|row| row.key.as_str())
            .collect();
        self.chosen.retain(|id| files.contains(id));
    }

    /// The keys of the tree's rows, top first.
    fn keys(&self) -> Vec<&str> {
        self.shown.iter().map(|row| row.key.as_str()).collect()
    }

    /// The rows the tree shows as selected, with the row a range grows from and the row keys
    /// act from.
    pub fn selection(&self) -> Selected {
        self.chosen.on(&self.keys())
    }

    /// Sets the tree's selection to `chosen`. One file chosen alone shows beside the sidebar
    /// (`show_chosen`): what is selected is what shows.
    fn choose(&mut self, chosen: Chosen) -> DriveResult<()> {
        self.chosen = chosen;
        self.show_chosen()
    }

    /// Shows the one file chosen alone in the tree: in the tab that already shows it, else
    /// beside the sidebar in the active tab. A folder, a group, a
    /// file whose bytes may not be read, or nothing chosen leaves the tab as it is.
    fn show_chosen(&mut self) -> DriveResult<()> {
        let [id] = &self.chosen.ids[..] else {
            return Ok(());
        };
        let id = id.clone();
        if self.select_tab_of(&id) {
            return Ok(());
        }
        let row = self
            .shown
            .iter()
            .find(|row| row.key == id && !row.placeholder && !row.holds_files);
        let Some(parent) = row.map(|row| row.parent.clone()) else {
            return Ok(());
        };
        let (anchor, focus) = (self.chosen.anchor.clone(), self.chosen.focus.clone());
        if let Some(entry) = self.workspace.entry_in(&parent, &id)?.filter(is_readable) {
            self.show_opened(Opened::of(entry));
            // The row the next range grows from is the one the press or key left it at.
            (self.chosen.anchor, self.chosen.focus) = (anchor, focus);
        }
        Ok(())
    }

    /// A press on `row` of the tree (`None`: the space under its rows, which selects nothing)
    /// with `mode`'s keys held (`row_pointer`).
    pub fn press_row(&mut self, row: Option<usize>, mode: Mode) -> DriveResult<()> {
        let keys = self.keys();
        let chosen = match row.filter(|&row| row < keys.len()) {
            Some(row) => self.chosen.press(&keys, row, mode),
            None => self.chosen.cleared(),
        };
        self.choose(chosen)
    }

    /// A key that moves the selection (`row_keys::Intent::Move`). Returns the row it moved to.
    pub fn step_rows(
        &mut self,
        direction: crate::list::row_keys::Direction,
        range: bool,
    ) -> DriveResult<Option<usize>> {
        let chosen = self.chosen.step(&self.keys(), direction, range);
        self.choose(chosen)?;
        Ok(self.selection().focus)
    }

    /// The row at `row` alone, which the keys then act from.
    pub fn focus_row(&mut self, row: usize) -> DriveResult<()> {
        let keys = self.keys();
        if row >= keys.len() {
            return Ok(());
        }
        let chosen = Chosen::alone(&keys, row);
        self.choose(chosen)
    }

    /// Every row of the tree, as ⌘A selects them.
    pub fn select_all_rows(&mut self) -> DriveResult<()> {
        let chosen = self.chosen.all(&self.keys());
        self.choose(chosen)
    }

    /// Escape: nothing is selected. What the tab shows stays.
    pub fn clear_rows(&mut self) -> DriveResult<()> {
        self.choose(self.chosen.cleared())
    }

    /// Selects `rows`, as a check does: the anchor and focus stay as they were.
    pub fn set_rows(&mut self, rows: &[usize]) -> DriveResult<()> {
        let keys = self.keys();
        let ids = rows
            .iter()
            .filter_map(|&row| keys.get(row).map(|&key| key.to_owned()))
            .collect();
        let chosen = Chosen {
            ids,
            ..self.chosen.clone()
        };
        self.choose(chosen)
    }

    /// Handles `letter` typed in the tree at `now` (`row_keys::Typed`). Selects alone the first
    /// row whose name starts with the recent letters, which shows a file beside the sidebar.
    /// Returns that row, or `None` with nothing changed when no name matches.
    pub fn type_ahead(
        &mut self,
        letter: char,
        now: std::time::Instant,
    ) -> DriveResult<Option<usize>> {
        let typed = self.typed.add(letter, now).to_owned();
        let names: Vec<Option<&str>> = self
            .shown
            .iter()
            .map(|row| (!row.placeholder).then_some(row.name.as_str()))
            .collect();
        let Some(row) = crate::list::row_keys::typed_row(&names, &typed) else {
            return Ok(None);
        };
        self.set_rows(&[row])?;
        Ok(Some(row))
    }

    /// Whether the file at `row` of the tree may be picked up: a file the system lets move.
    fn movable(&self, row: usize) -> bool {
        self.shown.get(row).is_some_and(|shown| shown.movable)
    }

    /// What a drag starting on `row` of the tree carries (`Selected::pick_up`), selecting
    /// without showing anything. Nothing when the row or any selected file is fixed by the
    /// system.
    pub fn pick_up_rows(&mut self, row: usize) -> Vec<usize> {
        if !self.movable(row) {
            return Vec::new();
        }
        let shown = self.selection();
        let (carried, left) = shown.pick_up(row);
        let changed = left.rows != shown.rows;
        let left = Chosen::of(&left, &self.keys());
        if changed {
            self.chosen = left;
        } else {
            (self.chosen.anchor, self.chosen.focus) = (left.anchor, left.focus);
        }
        // One file the system keeps in place stops the whole drag.
        if carried.iter().all(|&row| self.movable(row)) {
            carried
        } else {
            Vec::new()
        }
    }

    /// A right click on `row` of the tree (`None`: its empty space). A row outside the
    /// selection is selected alone first, which opens nothing. The tree's commands then act in
    /// the clicked file's folder, or in the drive's own for the empty space. Returns the rows
    /// the menu is about: the selected files in the clicked file's folder; none for empty
    /// space.
    pub fn context_rows(&mut self, row: Option<usize>) -> Vec<usize> {
        let Some(row) = row.filter(|&row| self.is_file_row(row)) else {
            self.scope = None;
            return Vec::new();
        };
        if !self.selection().rows.contains(&row) {
            self.chosen.ids = vec![self.shown[row].key.clone()];
        }
        let selected = self.selection().rows;
        let (scope, group) = list_menu(&self.shown, &selected, row);
        self.scope = scope;
        group
    }

    /// Whether `row` of the tree is a file, not a placeholder or past the rows.
    fn is_file_row(&self, row: usize) -> bool {
        self.shown.get(row).is_some_and(|shown| !shown.placeholder)
    }

    /// The single selected file to rename on Return or F2. None when zero or several are
    /// selected, or the system fixes the file's name. The tree's commands then act in that
    /// file's folder.
    pub fn rename_row(&mut self) -> Option<usize> {
        let selected = self.selection().rows;
        self.scope = list_scope(&self.shown, &selected);
        let files: Vec<usize> = selected
            .iter()
            .copied()
            .filter(|&row| self.is_file_row(row))
            .collect();
        match files[..] {
            [row] if self.movable(row) => Some(row),
            _ => None,
        }
    }

    /// Lists the tree again, the folders open in place too, and looks again at what each tab
    /// shows.
    pub fn refresh(&mut self) -> DriveResult<()> {
        if let Ok(top) = self.workspace.all_contents(&Location::ROOT) {
            self.top = top.into();
        }
        self.children.clear();
        self.list_rows();
        if self.refresh_widgets() {
            self.keep_choices();
        }
        self.follow_look();
        for tab in 0..self.tabs.len() {
            self.refresh_tab(tab);
        }
        self.drop_empty_tabs();
        self.follow_tabs();
        self.revision += 1;
        Ok(())
    }

    /// Looks again at what tab `tab` shows: a file that has gone closes, and one renamed is
    /// called by its new name. A session and a web page are no file of the drive, and stay.
    fn refresh_tab(&mut self, tab: usize) {
        let Some((id, kind)) = self.tabs[tab]
            .opened
            .as_ref()
            .map(|opened| (opened.id.clone(), opened.kind))
        else {
            return;
        };
        if kind == EntryKind::Web || self.sessions.get(&id).is_some() {
            return;
        }
        let Ok(placed) = self.workspace.place_of(&id) else {
            return self.forget_gone(tab);
        };
        if let Some(opened) = self.tabs[tab].opened.as_mut() {
            opened.title = placed.title;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::row_keys::Direction;
    use std::fs;

    fn columns() -> (tempfile::TempDir, tempfile::TempDir, Columns) {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        fs::write(root.path().join("AGENTS.md"), b"x").expect("page");
        fs::write(root.path().join("Claude Code"), b"x").expect("a file");
        fs::create_dir_all(root.path().join("Films").join("Shots")).expect("folders");
        fs::write(root.path().join("Films").join("cut.mp4"), b"x").expect("clip");
        let workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        (root, metadata, Columns::open(workspace).expect("columns"))
    }

    /// The drive at `root` opened again, as at the next launch.
    fn reopened(root: &tempfile::TempDir, metadata: &tempfile::TempDir) -> Columns {
        let workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        Columns::open(workspace).expect("columns")
    }

    /// The tree's rows as the shell draws them, listed again: a file's name, or the words
    /// standing in for an open folder's files.
    fn listed(columns: &mut Columns) -> Vec<String> {
        let rows = columns.list_rows();
        columns.show_list(&rows);
        rows.iter()
            .map(|row| {
                row.placeholder.map_or_else(
                    || row.entry.title.clone(),
                    |placeholder| placeholder.words("en").to_owned(),
                )
            })
            .collect()
    }

    /// The row of the tree that shows the file named `title`, with the tree listed again.
    fn row_of(columns: &mut Columns, title: &str) -> usize {
        listed(columns)
            .iter()
            .position(|name| name == title)
            .expect(title)
    }

    /// The id of the file named `title` in the tree.
    fn id_of(columns: &mut Columns, title: &str) -> String {
        let rows = columns.list_rows();
        let row = rows
            .iter()
            .find(|row| row.placeholder.is_none() && row.entry.title == title)
            .expect(title);
        row.entry.id.clone()
    }

    /// Opens the folder named `title` in place, or closes it.
    fn toggle(columns: &mut Columns, title: &str) {
        let id = id_of(columns, title);
        columns.toggle_expanded(&id);
    }

    /// A plain press on the row of the file named `title`.
    fn press(columns: &mut Columns, title: &str) {
        let row = row_of(columns, title);
        columns.press_row(Some(row), Mode::Replace).expect(title);
    }

    /// A ⌘ press on the row of the file named `title`.
    fn press_also(columns: &mut Columns, title: &str) {
        let row = row_of(columns, title);
        columns.press_row(Some(row), Mode::Toggle).expect(title);
    }

    /// The names of the rows selected in the tree.
    fn chosen_titles(columns: &Columns) -> Vec<String> {
        let rows = columns.selection().rows;
        rows.iter()
            .map(|&row| columns.shown[row].name.clone())
            .collect()
    }

    /// The name of what the active tab shows.
    fn opened_title(columns: &Columns) -> Option<&str> {
        columns.opened().map(|opened| opened.title.as_str())
    }

    #[test]
    fn pinning_a_widget_leaves_the_tab_and_selection_alone_and_survives_restart() {
        let (root, metadata, mut columns) = columns();
        let page = root.path().join("Today.HTML");
        fs::write(&page, b"<h1>Today</h1>").expect("live page");
        columns.refresh().expect("relist");
        let id = id_of(&mut columns, "Today.HTML");
        let note = id_of(&mut columns, "AGENTS");
        press(&mut columns, "AGENTS");
        assert_eq!(columns.widget_action(&note), None);
        assert_eq!(columns.widget_action(&id), Some(WidgetAction::Pin));
        columns.change_widget(&id, WidgetAction::Pin);
        columns.change_widget(&id, WidgetAction::Pin);
        assert_eq!(columns.widgets().len(), 1);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert_eq!(chosen_titles(&columns), ["AGENTS"]);
        assert_eq!(columns.open_widget_action(), None);
        press(&mut columns, "Today.HTML");
        assert_eq!(columns.open_widget_action(), Some(WidgetAction::Remove));
        assert_eq!(columns.tab_drive_file(0), Some(id.clone()));
        let mut again = reopened(&root, &metadata);
        assert_eq!(again.widgets()[0].path, fs::canonicalize(&page).unwrap());
        assert_eq!(again.widget_action(&id), Some(WidgetAction::Remove));
        press(&mut again, "Today.HTML");
        again.change_open_widget(WidgetAction::Remove);
        assert_eq!(again.open_widget_action(), Some(WidgetAction::Pin));
        assert!(reopened(&root, &metadata).widgets().is_empty());
        assert!(page.is_file());
    }

    #[test]
    fn widgets_follow_renames_but_never_open_changed_kinds() {
        let (root, metadata, mut columns) = columns();
        let page = root.path().join("Films").join("Cuts.htm");
        fs::write(&page, b"Live").unwrap();
        let id = columns.workspace().id_at(&page).unwrap();
        columns.change_widget(&id, WidgetAction::Pin);
        columns.rename_id(&id, "Scenes.html").unwrap();
        assert!(columns.widgets()[0].path.ends_with("Scenes.html"));
        let mut again = reopened(&root, &metadata);
        assert_eq!(again.widgets().len(), 1);
        let renamed = again
            .workspace()
            .id_at(&page.with_file_name("Scenes.html"))
            .unwrap();
        again.rename_id(&renamed, "Draft.txt").unwrap();
        assert!(again.widgets().is_empty());
        again.rename_id(&renamed, "Live.html").unwrap();
        again.change_widget(&renamed, WidgetAction::Pin);
        fs::remove_file(page.with_file_name("Live.html")).unwrap();
        again.refresh().unwrap();
        assert!(again.widgets().is_empty());
    }

    #[test]
    fn widgets_keep_their_places_space_and_visibility() {
        use crate::window::widgets::{Cells, LIMIT, MOST_SPACE, PAGES};
        let (root, metadata, mut columns) = columns();
        const MOST: usize = LIMIT * PAGES as usize;
        for n in 0..=MOST {
            fs::write(root.path().join(format!("{n}.html")), b"hello").unwrap();
        }
        columns.refresh().unwrap();
        for n in 0..=MOST {
            let id = id_of(&mut columns, &format!("{n}.html"));
            columns.change_widget(&id, WidgetAction::Pin);
        }
        assert_eq!(columns.widgets().len(), MOST);
        let id = columns.widgets()[0].id.clone();
        let next = columns.widgets()[1].cells;
        assert!(columns.put_widget(&id, next));
        let moved: Vec<Cells> = columns.widgets().iter().map(|page| page.cells).collect();
        assert_eq!(moved[0], next);
        assert!(!columns.place_widgets(&[(id, moved[1])]), "over another");
        columns.arrange_widgets(Arrangement {
            space: Some(900),
            ..Arrangement::default()
        });
        columns.toggle_widgets();
        let mut again = reopened(&root, &metadata);
        assert!(!again.widgets_show());
        assert_eq!(again.widgets_hidden(), Some(true));
        again.toggle_widgets();
        assert!(again.widgets_show());
        let kept: Vec<Cells> = again.widgets().iter().map(|page| page.cells).collect();
        assert_eq!(kept, moved);
        assert_eq!(again.widget_space(), MOST_SPACE);
    }

    #[test]
    fn home_has_the_pages_its_widgets_are_on_and_an_empty_one_to_move_them_to() {
        use crate::window::widgets::{Cells, ACROSS, DOWN};
        let (root, metadata, mut columns) = columns();
        let ids = ["a.html", "b.html", "c.html"].map(|name| {
            fs::write(root.path().join(name), b"hello").unwrap();
            columns.refresh().unwrap();
            id_of(&mut columns, name)
        });
        assert_eq!(columns.widget_page(), (0, 0));
        let whole = Cells::new(0, 0, ACROSS, DOWN);
        for (id, page) in ids.iter().zip(0..) {
            assert!(columns.pin_widget(id, Some(whole.on(page))));
            assert_eq!(
                columns.widget_page(),
                (page, page + 1),
                "a new one is in sight"
            );
        }
        // The page after the last is there only while they are moved.
        columns.turn_widgets(9);
        assert_eq!(columns.widget_page(), (2, 3));
        columns.edit_widgets(true);
        columns.turn_widgets(9);
        assert_eq!(columns.widget_page(), (3, 4));
        columns.edit_widgets(false);
        assert_eq!(columns.widget_page(), (2, 3));
        // A page left empty goes, and the one in sight stays in sight.
        columns.change_widget(&ids[0], WidgetAction::Remove);
        assert_eq!(columns.widget_page(), (1, 2));
        let on = |columns: &Columns| -> Vec<u16> {
            columns
                .widgets()
                .iter()
                .map(|widget| widget.cells.page)
                .collect()
        };
        assert_eq!(on(&columns), [0, 1]);
        let again = reopened(&root, &metadata);
        assert_eq!((on(&again), again.widget_page()), (vec![0, 1], (0, 2)));
    }

    #[test]
    fn a_change_to_the_widgets_is_taken_back_and_made_again() {
        use crate::window::widgets::{Cells, ACROSS, DOWN, SPACE};
        let (root, metadata, mut columns) = columns();
        let ids = ["a.html", "b.html"].map(|name| {
            fs::write(root.path().join(name), b"hello").unwrap();
            columns.refresh().unwrap();
            id_of(&mut columns, name)
        });
        let on = |columns: &Columns| -> Vec<(String, Cells)> {
            let pins = columns.widgets().iter();
            pins.map(|pin| (pin.id.clone(), pin.cells)).collect()
        };
        let places = [Cells::new(20, 24, 12, 8), Cells::new(0, 0, 20, 27).on(1)];
        assert_eq!(columns.widgets_undoable(), (false, false));
        for (id, place) in ids
            .iter()
            .zip([places[0], Cells::new(0, 0, ACROSS, DOWN).on(1)])
        {
            assert!(columns.pin_widget(id, Some(place)));
        }
        assert!(columns.place_widgets(&[(ids[1].clone(), places[1])]));
        let both: Vec<_> = ids.iter().cloned().zip(places).collect();
        assert_eq!(on(&columns), both);
        // One taken off by mistake is back where it was, at its size, on the page that shows.
        columns.turn_widgets(1);
        columns.change_widget(&ids[1], WidgetAction::Remove);
        assert_eq!(columns.widget_page(), (0, 1));
        columns.undo_widgets();
        assert_eq!(
            (on(&columns), columns.widget_page()),
            (both.clone(), (1, 2))
        );
        assert_eq!(on(&reopened(&root, &metadata)), both);
        columns.redo_widgets();
        assert_eq!(on(&columns), both[..1]);
        // So is the last one, which leaves nothing pinned, with the space there was.
        let space = Arrangement {
            space: Some(24),
            ..Arrangement::default()
        };
        assert!(columns.arrange_widgets(space.clone()));
        columns.change_widget(&ids[0], WidgetAction::Remove);
        assert!(columns.widgets_hidden().is_none());
        assert_eq!(columns.widgets_undoable(), (true, false));
        columns.undo_widgets();
        assert_eq!(
            (on(&columns), columns.widget_space()),
            (both[..1].to_vec(), 24)
        );
        // What changes nothing is no change, and hiding them has its own key.
        assert!(columns.arrange_widgets(space));
        columns.toggle_widgets();
        assert_eq!(columns.widgets_undoable(), (false, false), "out of sight");
        columns.toggle_widgets();
        assert_eq!(columns.widgets_undoable(), (true, true));
        columns.undo_widgets();
        assert_eq!(columns.widget_space(), SPACE);
        // A file that has gone does not come back, and what is left to undo is found past it.
        columns.undo_widgets();
        assert_eq!(on(&columns), both);
        fs::remove_file(root.path().join("b.html")).unwrap();
        columns.refresh().unwrap();
        columns.undo_widgets();
        assert_eq!(
            on(&columns),
            [],
            "past the size b had, to before a was pinned"
        );
        assert_eq!(columns.widgets_undoable(), (false, true));
        columns.undo_widgets();
        columns.redo_widgets();
        assert_eq!(on(&columns), both[..1]);
        // Away from Home nothing changes unseen, and a new change ends what could be made again.
        press(&mut columns, "AGENTS");
        assert_eq!(columns.widgets_undoable(), (false, false));
        columns.undo_widgets();
        assert_eq!(on(&columns), both[..1]);
        columns.open_home();
        columns.change_widget(&ids[0], WidgetAction::Remove);
        assert_eq!(columns.widgets_undoable(), (true, false));
    }

    #[test]
    fn home_laid_out_from_another_computer_is_one_change_to_take_back() {
        let (root, metadata, mut columns) = columns();
        for name in ["Clock.html", "List.html"] {
            fs::write(root.path().join(name), b"x").unwrap();
        }
        columns.refresh().unwrap();
        let id = |columns: &mut Columns, name: &str| {
            let path = columns.workspace().root().join(name);
            columns.workspace().id_at(&path).unwrap()
        };
        let (clock, list) = (
            id(&mut columns, "Clock.html"),
            id(&mut columns, "List.html"),
        );
        columns.pin_widget(&clock, None);
        let before = columns.look().widgets;
        columns.pin_widget(&list, None);
        let mut after = columns.look().widgets;
        columns.change_widget(&list, WidgetAction::Remove);
        assert_eq!(columns.look().widgets, before);

        // As it comes over a link: by path alone.
        after.pages.iter_mut().for_each(|page| page.id.clear());
        after.pages.reverse();
        columns.take_look(DriveLook {
            widgets: after,
            ..columns.look()
        });
        let ids: Vec<_> = columns
            .widgets()
            .iter()
            .map(|page| page.id.clone())
            .collect();
        assert_eq!(ids, [list, clock]);
        let again = Columns::open(Workspace::open(root.path(), metadata.path()).unwrap()).unwrap();
        assert_eq!(again.look().widgets, columns.look().widgets);
        columns.undo_widgets();
        assert_eq!(columns.look().widgets, before);
    }

    #[test]
    fn a_widgets_background_is_taken_back_and_outlives_other_changes() {
        use crate::window::widgets::{Background, Cells};
        let (root, _metadata, mut columns) = columns();
        fs::write(root.path().join("a.html"), b"hello").unwrap();
        columns.refresh().unwrap();
        let id = id_of(&mut columns, "a.html");
        assert!(columns.pin_widget(&id, Some(Cells::new(0, 0, 12, 8))));
        let stands_on = |columns: &Columns| columns.widgets()[0].background.clone();
        assert!(columns.arrange_widgets(Arrangement {
            backgrounds: vec![(id.clone(), Background::Clear)],
            ..Arrangement::default()
        }));
        columns.undo_widgets();
        assert_eq!(stands_on(&columns), Background::Theme);
        columns.redo_widgets();
        assert_eq!(stands_on(&columns), Background::Clear);
        // One that is moved and put back, or taken off and put back, stands on what it did.
        assert!(columns.place_widgets(&[(id.clone(), Cells::new(12, 0, 12, 8))]));
        columns.undo_widgets();
        assert_eq!(stands_on(&columns), Background::Clear);
        columns.change_widget(&id, WidgetAction::Remove);
        columns.undo_widgets();
        assert_eq!(stands_on(&columns), Background::Clear);
    }

    #[test]
    fn a_bad_widget_never_discards_the_sidebar_or_activates_an_unrelated_page() {
        let (root, metadata, mut columns) = columns();
        let page = root.path().join("Live.HTML");
        fs::write(&page, "live").unwrap();
        let page = page.canonicalize().unwrap();
        let last = root.path().join("Last.htm");
        fs::write(&last, "last page").unwrap();
        let last = last.canonicalize().unwrap();
        let elsewhere = metadata.path().join("Unrelated.html");
        fs::write(&elsewhere, "outside").unwrap();
        let folder = root.path().join("Folder.htm");
        fs::create_dir(&folder).unwrap();
        columns.set_sidebar_width(312.0, true);
        let path = metadata.path().join(VIEW_CHOICES_FILE);
        let mut kept: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        kept["widgets"] = serde_json::json!({
            "space": "wide",
            "pages": [{"path": page}, {"path": page, "weight": 1.0},
                {"path": elsewhere, "weight": 1.0}, {"path": folder, "weight": -1},
                {"path": last, "weight": 2.0, "size": "large", "cells": {"x": -4}}],
            "size": {"side": "unsupported", "width": 395}
        });
        fs::write(&path, kept.to_string()).unwrap();
        let again = reopened(&root, &metadata);
        assert_eq!(again.sidebar_width(), 312.0);
        assert_eq!(again.widgets().len(), 2);
        assert_eq!(again.widgets()[0].path, page);
        assert_eq!(again.widgets()[1].path, last);
        // Those from before there were places share Home, and one whose place can't be is given
        // one that leaves the other where it is.
        use crate::window::widgets::{evenly, Cells, SPACE};
        let places = |columns: &Columns| -> Vec<Cells> {
            columns.widgets().iter().map(|page| page.cells).collect()
        };
        assert_eq!(places(&again), evenly(2));
        assert_eq!(again.widget_space(), SPACE);
        let first = Cells::new(0, 0, 40, 20);
        kept["widgets"]["pages"][0]["cells"] = serde_json::json!(first);
        kept["widgets"]["pages"][4]["cells"] = serde_json::json!(first);
        fs::write(&path, kept.to_string()).unwrap();
        let now = places(&reopened(&root, &metadata));
        assert_eq!(now[0], first);
        assert!(crate::window::widgets::stand_apart(&now));
        // Pins that cannot be read at all cost only the pins.
        for bad in [
            serde_json::json!({"pages": "invalid"}),
            serde_json::json!(7),
        ] {
            kept["widgets"] = bad;
            fs::write(&path, kept.to_string()).unwrap();
            let again = reopened(&root, &metadata);
            assert_eq!(again.sidebar_width(), 312.0);
            assert!(again.widgets().is_empty());
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_widget_replaced_by_a_link_cannot_run_the_page_it_points_to() {
        let (root, metadata, mut columns) = columns();
        let live = root.path().join("Live.html");
        let elsewhere = metadata.path().join("Outside.html");
        fs::write(&live, "allowed").unwrap();
        fs::write(&elsewhere, "outside").unwrap();
        columns.refresh().unwrap();
        let id = id_of(&mut columns, "Live.html");
        columns.change_widget(&id, WidgetAction::Pin);
        assert_eq!(columns.widgets().len(), 1);
        fs::remove_file(&live).unwrap();
        std::os::unix::fs::symlink(elsewhere, live).unwrap();
        assert!(reopened(&root, &metadata).widgets().is_empty());
        columns.refresh().unwrap();
        assert!(columns.widgets().is_empty());
    }

    #[test]
    fn showing_widgets_checks_files_that_changed_while_their_folders_were_unwatched() {
        let (root, _, mut columns) = columns();
        let path = root.path().join("Films").join("Watch.htm");
        fs::write(&path, "dashboard").unwrap();
        let id = columns.workspace().id_at(&path).unwrap();
        columns.change_widget(&id, WidgetAction::Pin);
        assert_eq!(columns.widgets().len(), 1);
        columns.toggle_widgets();
        fs::remove_file(&path).unwrap();
        columns.toggle_widgets();
        assert!(columns.widgets().is_empty());
    }

    #[test]
    fn the_open_tabs_come_back_at_the_next_launch() {
        let (root, metadata, mut columns) = columns();
        // The first tab shows the clip in Films; the second shows AGENTS.
        toggle(&mut columns, "Films");
        press(&mut columns, "cut.mp4");
        columns.open_home();
        press(&mut columns, "AGENTS");
        columns.select_tab(0);
        columns.keep_tabs();

        let mut again = reopened(&root, &metadata);
        assert_eq!((again.tab_count(), again.active_tab()), (2, Some(0)));
        assert_eq!(opened_title(&again), Some("cut.mp4"));
        assert_eq!(
            listed(&mut again),
            ["AGENTS", "Claude Code", "Films", "cut.mp4", "Shots"],
            "the folder the shown file is in is open"
        );
        assert_eq!(chosen_titles(&again), ["cut.mp4"]);
        again.select_tab(1);
        assert_eq!(opened_title(&again), Some("AGENTS"));

        // A tab whose file is gone does not come back: it was in use, so Home shows.
        again.select_tab(0);
        again.keep_tabs();
        fs::remove_dir_all(root.path().join("Films")).expect("gone");
        let mut gone = reopened(&root, &metadata);
        assert_eq!((gone.tab_count(), gone.active_tab()), (1, None));
        assert_eq!(gone.opened(), None);
        gone.select_tab(0);
        assert_eq!(opened_title(&gone), Some("AGENTS"));
    }

    /// Tabs kept by a version that had folder views name a `folder` and a `changes` path. The
    /// file still loads: such tabs show nothing, so one Home tab stands for them, and Settings is
    /// still Settings.
    #[test]
    fn tabs_kept_by_a_version_with_folder_views_still_load() {
        let (root, metadata, _columns) = columns();
        let films = root.path().join("Films");
        let kept = serde_json::json!({
            "tabs": [
                { "folder": films, "opened": null, "changes": null, "settings": false },
                { "folder": null, "opened": null, "changes": root.path(), "settings": false },
                { "folder": null, "opened": null, "changes": null, "settings": true },
            ],
            "active": 1,
        });
        fs::write(metadata.path().join(TABS_FILE), kept.to_string()).expect("kept");
        let columns = reopened(&root, &metadata);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, None));
        assert_eq!(columns.tab_kind(0), 7);
    }

    /// A view kept by a version that had folder views names a view, a sort and list columns.
    /// The file still loads, and what it says of hidden files and the sidebar holds.
    #[test]
    fn a_view_kept_by_a_version_with_folder_views_still_loads() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        fs::write(root.path().join(".env"), b"x").expect("hidden");
        let kept = serde_json::json!({
            "view": "board",
            "columnCount": 5,
            "hiddenShown": true,
            "listColumns": [4, 9],
            "listSort": [3, false],
            "sidebarHidden": true,
        });
        fs::write(metadata.path().join(VIEW_CHOICES_FILE), kept.to_string()).expect("kept");
        let mut columns = reopened(&root, &metadata);
        assert!(columns.sidebar_hidden());
        assert_eq!(listed(&mut columns), [".env"]);
    }

    #[test]
    fn a_folder_opens_in_place_and_the_file_shown_stays() {
        let (_root, _metadata, mut columns) = columns();
        assert_eq!(listed(&mut columns), ["AGENTS", "Claude Code", "Films"]);
        press(&mut columns, "AGENTS");
        let films = id_of(&mut columns, "Films");

        // Return or a double click on a folder opens it under its row.
        columns.open_in(&Location::ROOT, &films).expect("opened");
        assert_eq!(
            listed(&mut columns),
            ["AGENTS", "Claude Code", "Films", "cut.mp4", "Shots"]
        );
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert!(!columns.can_go_back(), "a folder is nothing a tab shows");

        // Again, it closes.
        columns.open_in(&Location::ROOT, &films).expect("closed");
        assert_eq!(listed(&mut columns), ["AGENTS", "Claude Code", "Films"]);
        assert_eq!(opened_title(&columns), Some("AGENTS"));

        // A file opened shows beside the sidebar.
        let file = id_of(&mut columns, "Claude Code");
        columns.open_in(&Location::ROOT, &file).expect("a file");
        let opened = columns.opened().expect("opened");
        assert_eq!(
            (opened.kind, opened.title.as_str()),
            (EntryKind::File, "Claude Code")
        );
    }

    // It makes symbolic links, as Unix makes them.
    #[cfg(unix)]
    #[test]
    fn only_one_readable_file_selected_alone_shows_beside_the_sidebar() {
        let (root, _metadata, mut columns) = columns();
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("Elsewhere.md"), b"# Elsewhere\n").expect("page");
        std::os::unix::fs::symlink(
            outside.path().join("Elsewhere.md"),
            root.path().join("Elsewhere.md"),
        )
        .expect("link");
        columns.refresh().expect("refresh");

        press(&mut columns, "AGENTS");
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        // A folder selected alone is selected, and the file shown stays.
        press(&mut columns, "Films");
        assert_eq!(chosen_titles(&columns), ["Films"]);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        // So does a group.
        press(&mut columns, "Claude Code");
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        press_also(&mut columns, "AGENTS");
        assert_eq!(chosen_titles(&columns), ["AGENTS", "Claude Code"]);
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        // A link leading outside the drive is listed, and its bytes are not read.
        press(&mut columns, "Elsewhere");
        assert_eq!(chosen_titles(&columns), ["Elsewhere"]);
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        // Nothing selected leaves it too.
        columns.press_row(None, Mode::Replace).expect("empty space");
        assert!(chosen_titles(&columns).is_empty());
        assert_eq!(opened_title(&columns), Some("Claude Code"));
    }

    #[test]
    fn a_tab_is_named_and_marked_for_what_it_shows() {
        let (_root, _metadata, mut columns) = columns();
        // A folder selected or opened in place is the tree's: Home still shows.
        toggle(&mut columns, "Films");
        press(&mut columns, "Films");
        assert!(columns.at_home());
        press(&mut columns, "cut.mp4");
        assert_eq!(
            (columns.tab_kind(0), columns.tab_title(0).as_str()),
            (3, "cut.mp4")
        );
        // A session takes the file's place, and names the tab.
        let session = columns.start_terminal("en").expect("a session");
        assert_eq!(
            (columns.tab_kind(0), columns.tab_title(0).as_str()),
            (5, "Terminal")
        );
        assert_eq!(
            columns.tab_terminal(0).map(|opened| opened.id.as_str()),
            Some(session.as_str())
        );
        assert!(chosen_titles(&columns).is_empty(), "no row lists a session");
        // A file selected takes the session's place; the session stays open.
        press(&mut columns, "AGENTS");
        assert_eq!(columns.tab_kind(0), 3);
        assert_eq!(columns.tab_terminal(0), None);
        assert!(columns.session(&session).is_some());
    }

    /// A page five folders down, in folders named with spaces and other alphabets: gone to
    /// by its path, its folders open in the tree, it shows beside the sidebar, and its path is
    /// the file's own.
    #[test]
    fn a_page_deep_in_folders_shows_with_its_folders_open() {
        let (root, _metadata, mut columns) = columns();
        let deep = root
            .path()
            .join("Deep one/Två mapp/三 folder/Four four/Five");
        std::fs::create_dir_all(&deep).expect("folders");
        std::fs::write(deep.join("Deep page.md"), "# Deep page\n\nWords.\n").expect("page");
        columns.refresh().expect("refresh");
        columns
            .go_to_path(&deep.join("Deep page.md"))
            .expect("gone to");
        assert_eq!(
            listed(&mut columns),
            [
                "AGENTS",
                "Claude Code",
                "Deep one",
                "Två mapp",
                "三 folder",
                "Four four",
                "Five",
                "Deep page",
                "Films"
            ]
        );
        let rows = columns.list_rows();
        assert_eq!(rows[7].depth, 5);
        assert_eq!(chosen_titles(&columns), ["Deep page"]);
        assert_eq!(
            columns.opened().map(|opened| opened.kind),
            Some(EntryKind::Page)
        );
        assert_eq!(
            (columns.tab_kind(0), columns.tab_title(0).as_str()),
            (3, "Deep page")
        );
        let id = columns.opened().expect("open").id.clone();
        assert_eq!(
            columns.workspace().path_of(&id).expect("path"),
            std::fs::canonicalize(deep.join("Deep page.md")).expect("real")
        );
    }

    #[test]
    fn hiding_the_sidebar_gives_the_file_shown_the_whole_window() {
        let (root, metadata, mut columns) = columns();
        assert!(!columns.sidebar_hidden() && !columns.opened_fills_tab());
        columns.toggle_sidebar();
        assert!(columns.sidebar_hidden());
        assert!(!columns.opened_fills_tab(), "nothing is shown to fill it");
        columns.toggle_sidebar();
        press(&mut columns, "AGENTS");
        assert!(!columns.opened_fills_tab(), "beside the sidebar");
        let revision = columns.revision();
        columns.toggle_sidebar();
        assert!(columns.opened_fills_tab());
        assert!(columns.revision() > revision, "the window draws again");

        // The sidebar stays away at the next launch, and comes back when asked.
        drop(columns);
        let mut again = reopened(&root, &metadata);
        assert!(again.sidebar_hidden());
        again.toggle_sidebar();
        drop(again);
        assert!(!reopened(&root, &metadata).sidebar_hidden());
    }

    #[test]
    fn back_and_forward_walk_what_the_tab_showed() {
        let (root, _metadata, mut columns) = columns();
        assert!(!columns.can_go_back());
        press(&mut columns, "AGENTS");
        assert!(
            !columns.can_go_back(),
            "the first thing shown has nothing before it"
        );
        press(&mut columns, "Claude Code");
        toggle(&mut columns, "Films");
        press(&mut columns, "cut.mp4");
        let session = columns.start_terminal("en").expect("a session");

        columns.go_back();
        assert_eq!(opened_title(&columns), Some("cut.mp4"));
        assert_eq!(chosen_titles(&columns), ["cut.mp4"], "its row is selected");
        columns.go_back();
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        columns.go_forward();
        columns.go_forward();
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(session.as_str())
        );
        assert!(!columns.can_go_forward());

        // A file that has gone since is passed over.
        fs::remove_file(root.path().join("Films").join("cut.mp4")).expect("gone");
        columns.refresh().expect("refresh");
        columns.go_back();
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        columns.go_back();
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert!(!columns.can_go_back());
        // Showing something else ends the way forward.
        assert!(columns.can_go_forward());
        press(&mut columns, "Claude Code");
        assert!(!columns.can_go_forward());
    }

    #[test]
    fn a_file_shown_by_its_details_alone_opens_in_its_application_when_asked() {
        let (root, _metadata, mut columns) = columns();
        fs::write(root.path().join("installer.dmg"), b"koly\x00\x00binary").expect("disk image");
        fs::write(root.path().join("notes.log"), b"words").expect("text");
        columns.refresh().expect("refresh");
        columns.open_shown_elsewhere();
        assert_eq!(columns.take_opened_elsewhere(), None, "no file is shown");
        press(&mut columns, "installer.dmg");
        assert_eq!(
            columns.take_opened_elsewhere(),
            None,
            "showing it opens nothing"
        );
        columns.open_shown_elsewhere();
        let path = columns.take_opened_elsewhere().expect("handed on");
        assert!(path.ends_with("installer.dmg"));
        assert_eq!(
            opened_title(&columns),
            Some("installer.dmg"),
            "it stays shown"
        );
        press(&mut columns, "notes.log");
        columns.open_shown_elsewhere();
        assert_eq!(columns.take_opened_elsewhere(), None, "the window shows it");
    }

    /// A file the window cannot show goes to its own application when opened: the tab stays
    /// as it is.
    // It makes symbolic links, as Unix makes them.
    #[cfg(unix)]
    #[test]
    fn a_file_with_no_viewer_opens_in_its_application() {
        let (root, _metadata, mut columns) = columns();
        fs::write(root.path().join("installer.dmg"), b"koly\x00\x00binary").expect("disk image");
        fs::write(root.path().join("notes.log"), b"words").expect("text");
        columns.refresh().expect("refresh");
        let image = id_of(&mut columns, "installer.dmg");
        columns.open_in_folder(&image).expect("open");
        assert!(columns.opened().is_none(), "nothing opens in the window");
        let path = columns
            .take_opened_elsewhere()
            .expect("handed to its application");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("installer.dmg")
        );
        assert!(columns.take_opened_elsewhere().is_none(), "once");
        // Selected, it shows beside the sidebar as what is known of it, and goes nowhere.
        press(&mut columns, "installer.dmg");
        assert_eq!(opened_title(&columns), Some("installer.dmg"));
        assert!(columns.take_opened_elsewhere().is_none());
        // A link to a page outside the drive is listed and does not open.
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("Elsewhere.md"), b"# Elsewhere\n").expect("page");
        std::os::unix::fs::symlink(
            outside.path().join("Elsewhere.md"),
            root.path().join("Elsewhere.md"),
        )
        .expect("link");
        columns.refresh().expect("refresh");
        let link = id_of(&mut columns, "Elsewhere");
        columns.open_in_folder(&link).expect("open");
        assert!(
            columns.opened().is_none_or(|opened| opened.id != link)
                && columns.take_opened_elsewhere().is_none()
        );
        // Text shows in the window.
        let log = id_of(&mut columns, "notes.log");
        columns.open_in_folder(&log).expect("open");
        assert!(columns.take_opened_elsewhere().is_none());
        assert_eq!(opened_title(&columns), Some("notes.log"));
    }

    #[test]
    fn a_folder_open_in_place_lists_its_files_and_they_take_commands() {
        let (root, _metadata, mut columns) = columns();
        let films = id_of(&mut columns, "Films");
        columns.toggle_expanded(&films);
        let shown: Vec<(String, u32)> = columns
            .list_rows()
            .into_iter()
            .map(|row| (row.entry.title, row.depth))
            .collect();
        assert_eq!(
            shown,
            [
                ("AGENTS".into(), 0),
                ("Claude Code".into(), 0),
                ("Films".into(), 0),
                ("cut.mp4".into(), 1),
                ("Shots".into(), 1)
            ]
        );
        assert!(columns.list_rows()[2].expanded);

        // An open folder with nothing in it says so.
        toggle(&mut columns, "Shots");
        let rows = columns.list_rows();
        assert_eq!(
            (rows[5].placeholder, rows[5].depth),
            (Some(Placeholder::Empty), 2)
        );
        assert_eq!(Placeholder::Empty.words("en"), "Empty folder");
        assert_eq!(
            Placeholder::Unreadable.words("en"),
            "Couldn’t open this folder"
        );

        // A nested file is renamed in the folder it is in.
        let clip = rows[3].entry.id.clone();
        assert_eq!(rows[3].parent.folder_id.as_deref(), Some(films.as_str()));
        columns.rename_id(&clip, "final.mp4").expect("rename");
        assert!(root.path().join("Films").join("final.mp4").exists());

        columns.toggle_expanded(&films);
        assert_eq!(columns.list_rows().len(), 3);
    }

    #[test]
    fn opening_one_folder_in_place_opens_no_other() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        fs::create_dir_all(root.path().join("Empty")).expect("folder");
        fs::create_dir_all(root.path().join("Folder A").join("Deeper")).expect("folder");
        fs::create_dir_all(root.path().join("Folder A").join("Inner")).expect("folder");
        let mut columns = reopened(&root, &metadata);
        for title in ["Empty", "Folder A"] {
            toggle(&mut columns, title);
        }
        let shown: Vec<(String, u32, bool)> = columns
            .list_rows()
            .into_iter()
            .map(|row| {
                (
                    row.placeholder.map_or(row.entry.title, |placeholder| {
                        placeholder.words("en").to_owned()
                    }),
                    row.depth,
                    row.expanded,
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("Empty".to_owned(), 0, true),
                ("Empty folder".to_owned(), 1, false),
                ("Folder A".to_owned(), 0, true),
                ("Deeper".to_owned(), 1, false),
                ("Inner".to_owned(), 1, false),
            ]
        );
    }

    #[test]
    fn a_file_or_session_a_tab_already_shows_is_shown_there_not_twice() {
        let (root, _metadata, mut columns) = columns();
        let session = columns.start_terminal("en").expect("started");
        // The session's agent opens a file: a new tab beside the session's.
        columns
            .open_from_outside(&root.path().join("AGENTS.md"), Opening::Front)
            .expect("a file");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        // The session's row goes back to its tab, and the file keeps the other one.
        columns.show_session(&session);
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(0)));
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*session)
        );
        columns.select_tab(1);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        // The file's row in the tree goes to its tab the same way, by a press or by Return.
        columns.select_tab(0);
        press(&mut columns, "AGENTS");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        columns.select_tab(0);
        let page = id_of(&mut columns, "AGENTS");
        columns.open_in_folder(&page).expect("opened");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        columns.select_tab(0);
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*session),
            "the session's tab still shows it"
        );
        // A file no tab shows still takes the place of what the tab in use showed.
        press(&mut columns, "Claude Code");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(0)));
        assert_eq!(opened_title(&columns), Some("Claude Code"));
    }

    #[test]
    fn a_file_another_program_opens_gets_its_own_tab_once() {
        let (root, _metadata, mut columns) = columns();
        let page = root.path().join("AGENTS.md");
        // The tab in use stays as it was; the file opens in a new tab beside it.
        press(&mut columns, "Claude Code");
        columns
            .open_from_outside(&page, Opening::Front)
            .expect("a file");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        columns.select_tab(0);
        assert_eq!(opened_title(&columns), Some("Claude Code"));

        // Asked again, it switches to that tab instead of opening another.
        columns
            .open_from_outside(&page, Opening::Front)
            .expect("again");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));

        // A folder opens in the tree with the folders it is in, selected, and takes no tab.
        columns
            .open_from_outside(&root.path().join("Films").join("Shots"), Opening::Front)
            .expect("a folder");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert_eq!(
            listed(&mut columns),
            [
                "AGENTS",
                "Claude Code",
                "Films",
                "cut.mp4",
                "Shots",
                "Empty folder"
            ]
        );
        assert_eq!(chosen_titles(&columns), ["Shots"]);
        assert_eq!(opened_title(&columns), Some("AGENTS"), "the tab stays");

        // A refused path adds no tab and leaves the active one.
        assert!(columns
            .open_from_outside(&root.path().join("missing"), Opening::Front)
            .is_err());
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
    }

    #[test]
    fn a_waiting_tab_that_comes_into_use_as_its_neighbour_closes_is_seen() {
        let (root, _metadata, mut columns) = columns();
        columns.start_terminal("en").expect("started");
        // Back in it from another tab: come to from Home, it would close to Home.
        columns.open_settings_tab();
        columns.close_tab(1);
        columns
            .open_from_outside(&root.path().join("AGENTS.md"), Opening::Behind)
            .expect("a file");
        assert!(columns.tab_unseen(1));
        columns.close_tab(0);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert!(!columns.tab_unseen(0));
    }

    #[test]
    fn a_file_another_program_opens_behind_waits_beside_the_tab_in_use() {
        let (root, _metadata, mut columns) = columns();
        let session = columns.start_terminal("en").expect("started");
        let page = root.path().join("AGENTS.md");
        // The person works in the session: its tab stays in use, and the file's tab waits
        // beside it, marked.
        columns
            .open_from_outside(&page, Opening::Behind)
            .expect("a file");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(0)));
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*session)
        );
        assert!(!columns.tab_unseen(0));
        assert!(columns.tab_unseen(1));
        columns.select_tab(1);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert!(!columns.tab_unseen(1), "seen once gone to");

        // Back in the session, the seen tab stays unmarked.
        columns.select_tab(0);
        assert!(!columns.tab_unseen(1));

        // Asked for again while its tab waits, nothing moves, and its tab is marked again: the
        // agent has something new in it.
        columns
            .open_from_outside(&page, Opening::Behind)
            .expect("again");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(0)));
        assert!(columns.tab_unseen(1));

        // Asked for in front, it shows and is seen.
        columns
            .open_from_outside(&page, Opening::Front)
            .expect("in front");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert!(!columns.tab_unseen(1));

        // The tab in use asked for behind is not marked: the person is looking at it.
        columns
            .open_from_outside(&page, Opening::Behind)
            .expect("in use");
        assert!(!columns.tab_unseen(1));
        columns.select_tab(0);

        // A refused path adds no tab and leaves the tab in use.
        assert!(columns
            .open_from_outside(&root.path().join("missing"), Opening::Behind)
            .is_err());
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(0)));
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*session)
        );
    }

    #[test]
    fn an_open_that_waits_leaves_what_the_person_selected_in_the_tree() {
        let (root, _metadata, mut columns) = columns();
        columns.start_terminal("en").expect("started");
        listed(&mut columns);
        press(&mut columns, "Films");
        let films = vec![id_of(&mut columns, "Films")];
        assert_eq!(columns.selected_ids(), films);
        // A file and a folder another program opens behind leave the folder selected, so ⌘⌫
        // would trash what the person chose.
        columns
            .open_from_outside(&root.path().join("AGENTS.md"), Opening::Behind)
            .expect("a file");
        listed(&mut columns);
        assert_eq!(columns.selected_ids(), films);
        columns
            .open_from_outside(&root.path().join("Films/Shots"), Opening::Behind)
            .expect("a folder");
        listed(&mut columns);
        assert_eq!(columns.selected_ids(), films);
        // One in front is what the person asked for: its row is selected.
        columns
            .open_from_outside(&root.path().join("AGENTS.md"), Opening::Front)
            .expect("in front");
        listed(&mut columns);
        assert_eq!(columns.selected_ids(), [id_of(&mut columns, "AGENTS")]);
    }

    #[test]
    fn a_file_another_program_sends_that_cannot_show_is_not_handed_back() {
        let (root, _metadata, mut columns) = columns();
        fs::write(root.path().join("installer.dmg"), b"koly\x00\x00binary").expect("image");
        columns.refresh().expect("refresh");
        let image = root.path().join("installer.dmg");
        // It takes no tab and is handed on to nothing, so an app that is the file's default
        // can't send it back.
        for _ in 0..5 {
            columns
                .open_from_outside(&image, Opening::Front)
                .expect("a file");
            assert_eq!(columns.tab_count(), 0);
            assert!(columns.take_opened_elsewhere().is_none(), "not handed on");
        }
    }

    #[test]
    fn a_path_outside_the_drive_or_gone_is_refused_and_changes_nothing() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        let deep = root.path().join("Docs").join("Deep");
        fs::create_dir_all(&deep).expect("folders");
        fs::write(deep.join("plan.md"), b"# Plan").expect("page");
        let mut columns = reopened(&root, &metadata);

        columns.go_to_path(&deep).expect("a folder");
        assert_eq!(listed(&mut columns), ["Docs", "Deep", "plan"]);
        assert_eq!(chosen_titles(&columns), ["Deep"]);
        assert!(columns.opened().is_none());

        columns.go_to_path(&deep.join("plan.md")).expect("a file");
        assert_eq!(opened_title(&columns), Some("plan"));

        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("x.txt"), b"x").expect("outside file");
        assert!(columns.go_to_path(&outside.path().join("x.txt")).is_err());
        assert!(columns.go_to_path(&root.path().join("missing")).is_err());
        assert_eq!(opened_title(&columns), Some("plan"));
        assert_eq!(listed(&mut columns), ["Docs", "Deep", "plan"]);
    }

    #[test]
    fn hidden_files_show_when_asked_and_at_the_next_launch() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        fs::write(root.path().join("notes.txt"), b"x").expect("file");
        fs::write(root.path().join(".env"), b"x").expect("hidden");
        let mut columns = reopened(&root, &metadata);
        assert_eq!(listed(&mut columns), ["notes.txt"]);
        assert!(columns.toggle_hidden().expect("show hidden"));
        assert_eq!(listed(&mut columns), [".env", "notes.txt"]);
        drop(columns);
        let mut again = reopened(&root, &metadata);
        assert_eq!(listed(&mut again), [".env", "notes.txt"]);
        assert!(!again.toggle_hidden().expect("hide"));
        assert_eq!(listed(&mut again), ["notes.txt"]);
    }

    #[test]
    fn each_tab_shows_its_own_file() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_home();
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, None));
        assert!(columns.opened().is_none(), "Home shows no file");
        assert!(chosen_titles(&columns).is_empty());
        assert_eq!(columns.tab_title(0), "AGENTS");
        press(&mut columns, "Claude Code");

        columns.select_tab(0);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert_eq!(chosen_titles(&columns), ["AGENTS"]);

        columns.close_tab(0);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        columns.close_tab(0);
        assert_eq!((columns.tab_count(), columns.active_tab()), (0, None));
    }

    #[test]
    fn a_tabs_menu_sends_the_file_it_shows_and_nothing_for_a_session_a_web_page_or_a_file_gone() {
        let (root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_home();
        columns.start_terminal("en").expect("a session");
        columns.open_web(Some("https://example.com/"), Opening::Behind);
        let page = id_of(&mut columns, "AGENTS");
        assert_eq!(columns.tab_count(), 3);
        assert_eq!(
            [0, 1, 2, 3].map(|tab| columns.tab_drive_file(tab)),
            [Some(page), None, None, None]
        );
        fs::remove_file(root.path().join("AGENTS.md")).expect("gone");
        assert_eq!(columns.tab_drive_file(0), None);
    }

    #[test]
    fn a_closed_tab_reopens_where_it_stood_showing_what_it_showed() {
        let (_root, _metadata, mut columns) = columns();
        assert!(!columns.can_reopen_closed_tab());
        // A tab showing a file, a second showing a session, and a third another file.
        press(&mut columns, "AGENTS");
        columns.open_home();
        let terminal = columns.start_terminal("en").expect("a session");
        columns.open_home();
        press(&mut columns, "Claude Code");
        assert_eq!(columns.tab_count(), 3);

        columns.close_tab(1);
        columns.close_tab(1);
        assert_eq!(columns.tab_count(), 1);
        assert!(columns.can_reopen_closed_tab());

        // The last closed comes back first, then the one before it, each where it stood.
        columns.reopen_closed_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        columns.reopen_closed_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (3, Some(1)));
        assert_eq!(
            columns.tab_terminal(1).map(|opened| opened.id.clone()),
            Some(terminal)
        );
        assert!(!columns.can_reopen_closed_tab());
        // Nothing left: nothing changes.
        columns.reopen_closed_tab();
        assert_eq!(columns.tab_count(), 3);
    }

    #[test]
    fn a_document_is_let_go_of_once_no_tab_shows_it() {
        let (root, _metadata, mut columns) = columns();
        for name in ["Letter.rtf", "Other.rtf"] {
            std::fs::write(root.path().join(name), r"{\rtf1 Hello}").expect("a letter");
        }
        let letter = root.path().join("Letter.rtf").canonicalize().expect("it");
        for name in ["Letter.rtf", "Other.rtf"] {
            let path = letter.with_file_name(name);
            columns
                .open_from_outside(&path, Opening::Front)
                .expect("opened");
        }
        // Asked of itself: the document last read is the whole process's, and other tests close
        // tabs meanwhile.
        columns.close_tab(1);
        assert!(!columns.is_done_with(Some(&letter)));
        columns.close_tab(0);
        assert!(columns.is_done_with(Some(&letter)));
        assert!(!columns.is_done_with(None));
    }

    #[test]
    fn ending_a_session_closes_the_tabs_that_show_it_and_the_last_shows_home() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_home();
        let session = columns.start_terminal("en").expect("in the second tab");
        columns.open_home();
        press(&mut columns, "Claude Code");
        assert_eq!(columns.tab_count(), 3);
        columns.end_session(&session);
        assert_eq!(columns.tab_count(), 2, "the tab that showed it closed");
        assert!(columns.session(&session).is_none(), "it is open no longer");
        // In the last tab: Home shows.
        columns.close_tab(1);
        columns.close_tab(0);
        let alone = columns.start_terminal("en").expect("in the only tab");
        assert_eq!(columns.tab_count(), 1);
        columns.end_session(&alone);
        assert!(columns.at_home());
        assert_eq!(columns.tab_count(), 0);
    }

    #[test]
    fn a_session_starts_in_the_folder_worked_in_and_writes_nothing_there() {
        let (root, _metadata, mut columns) = columns();
        let real = |folder: &str| fs::canonicalize(root.path().join(folder)).expect("real");
        let folder_of = |columns: &Columns, id: &str| {
            columns
                .session(id)
                .map(|session| session.folder.clone())
                .expect("a session")
        };
        // Nothing selected: the drive's own folder.
        let first = columns.start_terminal("en").expect("started");
        assert_eq!(folder_of(&columns, &first), real(""));
        // A folder selected alone: inside it.
        press(&mut columns, "Films");
        let before: Vec<_> = fs::read_dir(root.path().join("Films"))
            .expect("Films")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        let inside = columns.start_terminal("en").expect("started");
        let after: Vec<_> = fs::read_dir(root.path().join("Films"))
            .expect("Films")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(before, after, "a session is no file");
        assert_eq!(folder_of(&columns, &inside), real("Films"));
        // Files selected in one folder opened in place: that folder.
        toggle(&mut columns, "Films");
        press(&mut columns, "cut.mp4");
        press_also(&mut columns, "Shots");
        let shared = columns.start_terminal("en").expect("started");
        assert_eq!(folder_of(&columns, &shared), real("Films"));
        // Files of different folders, or of the drive's own: the drive's own.
        press(&mut columns, "cut.mp4");
        press_also(&mut columns, "AGENTS");
        let apart = columns.start_terminal("en").expect("started");
        assert_eq!(folder_of(&columns, &apart), real(""));
        press(&mut columns, "AGENTS");
        let top = columns.start_terminal("en").expect("started");
        assert_eq!(folder_of(&columns, &top), real(""));
        // Each shows in the tab in use, in place of what it showed; all stay open.
        assert_eq!(columns.tab_count(), 1);
        assert_eq!(columns.sessions().len(), 5);
        let filling = columns.tab_terminal(0).expect("a session shows");
        assert_eq!(
            (filling.id.as_str(), filling.title.as_str()),
            (top.as_str(), "Terminal")
        );
    }

    #[test]
    fn a_session_shows_beside_the_sidebar_and_comes_back_at_the_next_launch() {
        let (root, metadata, mut columns) = columns();
        toggle(&mut columns, "Films");
        let id = columns.start_terminal("en").expect("started");
        // The tab and the tree stay; the session shows beside them.
        assert_eq!(columns.tab_count(), 1);
        assert_eq!(
            listed(&mut columns),
            ["AGENTS", "Claude Code", "Films", "cut.mp4", "Shots"]
        );
        assert!(!columns.opened_fills_tab());
        // A relisting keeps it open, and showing it again changes nothing.
        columns.refresh().expect("refresh");
        let revision = columns.revision();
        columns.show_session(&id);
        assert_eq!(columns.revision(), revision);
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*id)
        );
        // The session and the tab showing it come back at the next launch.
        columns.keep_tabs();
        let again = reopened(&root, &metadata);
        assert_eq!(again.sessions(), columns.sessions());
        assert_eq!(again.opened().map(|opened| opened.id.as_str()), Some(&*id));
        // Another session takes its place beside the sidebar; both stay open.
        let films = id_of(&mut columns, "Films");
        let other = columns
            .start_terminal_inside(&films, "en")
            .expect("a second");
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*other)
        );
        assert_eq!((columns.tab_count(), columns.sessions().len()), (1, 2));
        // Its row in the sessions list shows the first again.
        columns.show_session(&id);
        assert_eq!(
            columns.opened().map(|opened| opened.id.as_str()),
            Some(&*id)
        );
        // An ended session does not come back.
        columns.end_session(&other);
        assert_eq!(reopened(&root, &metadata).sessions().len(), 1);
    }

    #[test]
    fn a_session_shown_from_settings_takes_a_tab_of_its_own() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_home();
        let session = columns.start_terminal("en").expect("in the second tab");
        columns.select_tab(0);
        columns.open_settings_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (3, Some(1)));
        // The tab that shows it is selected; Settings stays Settings.
        columns.show_session(&session);
        assert_eq!((columns.tab_count(), columns.active_tab()), (3, Some(2)));
        assert_eq!(columns.tab_kind(1), 7);
        // With no tab showing it, it opens one.
        columns.close_tab(2);
        columns.select_tab(1);
        columns.show_session(&session);
        assert_eq!((columns.tab_count(), columns.active_tab()), (3, Some(2)));
        assert_eq!(columns.tab_terminal_ids(2), std::slice::from_ref(&session));
    }

    #[test]
    fn a_session_of_another_computer_is_opened_once_and_shown_again() {
        use crate::terminal::launch::Elsewhere;
        let (_root, _metadata, mut columns) = columns();
        let far = Elsewhere {
            computer: "ab12".to_owned(),
            session: "one".to_owned(),
        };
        press(&mut columns, "AGENTS");
        columns.open_home();
        columns.show_far_session(&far, "Shell");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert_eq!(columns.tab_title(1), "Shell");
        assert_eq!(columns.tab_terminal_ids(1), [far.id()]);
        columns.select_tab(0);
        // Shown again, it is the same session in the tab it fills.
        columns.show_far_session(&far, "Shell");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert_eq!(columns.sessions().len(), 1);
        // One never opened here is listed first, and then takes a tab of its own.
        let other = Elsewhere {
            session: "two".to_owned(),
            ..far
        };
        columns.show_in_tab(&other.id());
        assert_eq!(columns.tab_count(), 2, "nothing is known of it");
        columns.list_far_session(&other, "Shell");
        assert_eq!(columns.tab_count(), 2);
        columns.show_in_tab(&other.id());
        assert_eq!((columns.tab_count(), columns.active_tab()), (3, Some(2)));
        assert_eq!(columns.tab_terminal_ids(2), [other.id()]);
    }

    #[test]
    fn a_tab_names_the_session_it_shows() {
        let (_root, _metadata, mut columns) = columns();
        assert!(columns.tab_terminal_ids(0).is_empty());
        let session = columns.start_terminal("en").expect("started");
        assert_eq!(columns.tab_terminal_ids(0), std::slice::from_ref(&session));
    }

    #[test]
    fn the_sessions_line_is_kept_once_a_drag_ends() {
        let (root, metadata, mut columns) = columns();
        assert_eq!(columns.sessions_share(), None);
        let reopen = |root: &tempfile::TempDir, metadata: &tempfile::TempDir| {
            Columns::open(Workspace::open(root.path(), metadata.path()).expect("open"))
                .expect("columns")
        };
        // Moving is not yet kept; letting go is, and a share past the column is ignored.
        columns.set_sessions_share(Some(0.25), false);
        assert_eq!(columns.sessions_share(), Some(0.25));
        columns.set_sessions_share(Some(0.6), true);
        columns.set_sessions_share(Some(7.0), false);
        drop(columns);
        let mut columns = reopen(&root, &metadata);
        assert_eq!(columns.sessions_share(), Some(0.6));
        // A double click forgets it, so the list has half the sidebar again.
        columns.set_sessions_share(None, true);
        drop(columns);
        assert_eq!(reopen(&root, &metadata).sessions_share(), None);
    }

    #[test]
    fn tabs_put_away_by_a_version_with_spaces_open_in_the_one_row_and_none_is_lost() {
        let (root, metadata, columns) = columns();
        drop(columns);
        let agents = root.path().join("AGENTS.md");
        let clip = root.path().join("Films").join("cut.mp4");
        // As a version before 2026-12-21 kept them while it showed Films alone: that folder's
        // tabs, then the tabs it had put away for the whole drive and for another folder.
        let kept = serde_json::json!({
            "tabs": [{ "opened": [clip, false], "scroll": 40.0 }],
            "active": 0,
            "away": [
                {
                    "space": null,
                    "tabs": [{}, { "opened": [agents, false] }, { "settings": true }],
                    "active": 1
                },
                {
                    "space": root.path().join("Films").join("Shots"),
                    "tabs": [{ "opened": [clip, false] }, { "web": null }],
                    "active": 0
                }
            ]
        });
        fs::write(metadata.path().join(TABS_FILE), kept.to_string()).expect("kept");
        let view = serde_json::json!({ "space": root.path().join("Films") });
        fs::write(metadata.path().join(VIEW_CHOICES_FILE), view.to_string()).expect("kept");
        let mut again = reopened(&root, &metadata);
        // The tree lists the whole drive, whatever folder was shown alone.
        assert!(listed(&mut again).contains(&"AGENTS".to_owned()));
        // The open tab first, then each put-away tab that showed something not open already.
        let shows =
            |columns: &Columns, tab: usize| (columns.tab_title(tab), columns.tabs[tab].settings);
        assert_eq!(again.tab_count(), 3);
        assert_eq!(shows(&again, 0), ("cut.mp4".to_owned(), false));
        assert_eq!(shows(&again, 1), ("AGENTS".to_owned(), false));
        assert!(shows(&again, 2).1, "Settings");
        assert_eq!((again.active_tab(), again.opened_scroll()), (Some(0), 40.0));
        // What is kept from now on has the one row, and it opens the same again.
        again.keep_tabs();
        drop(again);
        let text = fs::read_to_string(metadata.path().join(TABS_FILE)).expect("kept");
        assert!(!text.contains("away"), "{text}");
        assert_eq!(reopened(&root, &metadata).tab_count(), 3);
    }

    #[test]
    fn a_tab_shows_each_file_where_it_was_scrolled() {
        let (root, metadata, mut columns) = columns();
        fs::write(root.path().join("Notes.md"), b"x").expect("a page");
        columns.refresh().expect("listed");
        let id_of = |columns: &Columns, title: &str| {
            let entry = columns.top().iter().find(|entry| entry.title == title);
            entry.expect("listed").id.clone()
        };
        let (agents, notes) = (id_of(&columns, "AGENTS"), id_of(&columns, "Notes"));
        columns.open_in_folder(&agents).expect("opened");
        assert_eq!(columns.opened_scroll(), 0.0);
        columns.keep_opened_scroll(400.0);
        // Shown again where it is, it stays where it was.
        columns.open_in_folder(&agents).expect("opened");
        assert_eq!(columns.opened_scroll(), 400.0);
        // Another file starts at its top; Back and Forward return to where each was.
        columns.open_in_folder(&notes).expect("opened");
        assert_eq!(columns.opened_scroll(), 0.0);
        columns.keep_opened_scroll(90.0);
        columns.go_back();
        assert_eq!(columns.opened_scroll(), 400.0);
        columns.go_forward();
        assert_eq!(columns.opened_scroll(), 90.0);
        // Another tab leaves it where it was.
        columns.open_home();
        assert_eq!(columns.opened_scroll(), 0.0);
        columns.select_tab(0);
        assert_eq!(columns.opened_scroll(), 90.0);
        // So do closing the tab and opening it again, and the next launch.
        columns.close_tab(0);
        columns.reopen_closed_tab();
        assert_eq!(columns.opened_scroll(), 90.0);
        columns.keep_tabs();
        drop(columns);
        let mut again = reopened(&root, &metadata);
        assert_eq!(again.opened_scroll(), 90.0);
        // A view that reports no number keeps the top.
        again.keep_opened_scroll(f64::NAN);
        assert_eq!(again.opened_scroll(), 0.0);
    }

    #[test]
    fn the_sidebar_is_as_wide_as_it_was_left() {
        let (root, metadata, mut columns) = columns();
        assert_eq!(columns.sidebar_width(), crate::window::SIDEBAR_WIDTH);
        columns.set_sidebar_width(300.0, false);
        columns.set_sidebar_width(320.0, true);
        columns.set_sidebar_width(f64::NAN, false);
        drop(columns);
        let columns = Columns::open(Workspace::open(root.path(), metadata.path()).expect("open"))
            .expect("columns");
        assert_eq!(columns.sidebar_width(), 320.0);
    }

    #[test]
    fn the_drives_own_folder_stays_where_it_is() {
        use crate::workspace::{path_protection, Protection};
        use std::path::Path;
        let (root, home) = (Path::new("/Users/sam/Work"), Path::new("/Users/sam"));
        assert_eq!(
            path_protection(root, root, home, true),
            Some(Protection::Location)
        );
        assert_eq!(path_protection(&root.join("Films"), root, home, true), None);
        // A drive that is the whole disk protects the system's folders and the way home.
        let disk = Path::new("/");
        assert_eq!(
            path_protection(Path::new("/System/Library"), disk, home, true),
            Some(Protection::System)
        );
        assert_eq!(
            path_protection(Path::new("/usr/local/bin"), disk, home, true),
            None
        );
        assert_eq!(
            path_protection(Path::new("/usr/local"), disk, home, true),
            Some(Protection::Location)
        );
        assert_eq!(
            path_protection(Path::new("/Users"), disk, home, true),
            Some(Protection::Location)
        );
        assert_eq!(
            path_protection(Path::new("/System/Volumes/Data/Users"), disk, home, true),
            Some(Protection::Location)
        );
        assert_eq!(
            path_protection(home, disk, home, true),
            Some(Protection::Location)
        );
        assert_eq!(
            path_protection(&home.join("Desktop"), disk, home, true),
            None
        );
    }

    #[test]
    fn settings_open_in_one_tab_that_is_selected_again_closes_and_is_kept() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_settings_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert!(columns.active_settings());
        assert_eq!(
            (columns.tab_kind(1), columns.tab_glyph(1)),
            (7, crate::list::Glyph::Gear)
        );
        assert!(!columns.can_go_back() && !columns.can_go_forward());
        // The file's tab is as it was left; opening Settings again selects their tab.
        columns.select_tab(0);
        assert!(!columns.active_settings());
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        columns.open_settings_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        // The next launch opens the tab again.
        let kept = columns.kept_tab(&columns.tabs[1]);
        assert!(kept.settings);
        // It closes with its cross, and Reopen Closed Tab brings it back.
        columns.close_tab(1);
        assert_eq!(columns.tab_count(), 1);
        columns.reopen_closed_tab();
        assert!(columns.active_settings());
    }

    #[test]
    fn home_is_no_tab_and_stays_as_files_open_from_it() {
        let (_root, _metadata, mut columns) = columns();
        assert!(columns.at_home());
        assert_eq!((columns.tab_count(), columns.active_tab()), (0, None));
        press(&mut columns, "AGENTS");
        assert!(!columns.at_home());
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        columns.open_home();
        columns.open_home();
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, None));
        assert!(columns.opened().is_none() && !columns.can_go_back());
        // A file opened from Home has a tab of its own beside the one used last; one open already
        // is gone to.
        press(&mut columns, "Claude Code");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        columns.open_home();
        press(&mut columns, "AGENTS");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(0)));
        columns.open_home();
        columns.open_settings_tab();
        assert!(columns.active_settings() && !columns.at_home());
        // The tab used last is gone to from Home by a press on it too.
        columns.open_home();
        columns.select_tab(1);
        assert!(!columns.at_home());
    }

    #[test]
    fn closing_the_last_tab_shows_home_and_it_can_be_reopened() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.close_tab(0);
        assert!(columns.at_home());
        assert_eq!(columns.tab_count(), 0);
        columns.close_tab(0);
        columns.reopen_closed_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        // One closed while Home shows leaves Home showing.
        columns.open_home();
        columns.close_tab(0);
        assert!(columns.at_home());
    }

    #[test]
    fn a_tab_come_to_from_home_closes_to_home_and_not_to_its_neighbour() {
        let (root, _metadata, mut columns) = columns();
        columns.open_settings_tab();
        columns.open_home();
        // A new session, closed by its tab: Home, not the Settings left open beside it.
        let session = columns.start_terminal("en").expect("a session");
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        columns.close_tab(1);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, None));
        // Shown again from Home, in a new tab and then in the one it has, and ended.
        columns.show_session(&session);
        columns.open_home();
        columns.show_session(&session);
        assert_eq!(columns.active_tab(), Some(1));
        columns.end_session(&session);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, None));
        // Reopened from Home, and closed again.
        press(&mut columns, "AGENTS");
        columns.close_tab(1);
        columns.reopen_closed_tab();
        assert_eq!(columns.active_tab(), Some(1));
        columns.close_tab(1);
        assert!(columns.at_home());
        // Another tab closed meanwhile changes nothing.
        press(&mut columns, "AGENTS");
        columns.close_tab(0);
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        columns.open_settings_tab();
        // Come to from another tab, it closes to its neighbour, and so does the next.
        columns.select_tab(0);
        columns.close_tab(0);
        assert!(columns.active_settings() && !columns.at_home());
        // So does one another program opens in front of a tab, and from Home it closes to Home.
        let path = root.path().join("AGENTS.md");
        for (from_home, shows) in [(false, Some(0)), (true, None)] {
            if from_home {
                columns.open_home();
            }
            columns
                .open_from_outside(&path, Opening::Front)
                .expect("opened");
            assert_eq!(columns.active_tab(), Some(1));
            columns.close_tab(1);
            assert_eq!(columns.active_tab(), shows);
        }
        // One that waits behind leaves how the tab in use was come to, and waits on.
        press(&mut columns, "Claude Code");
        columns
            .open_from_outside(&path, Opening::Behind)
            .expect("opened");
        columns.close_tab(1);
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, None));
        assert!(columns.tab_unseen(1));
    }

    #[test]
    fn a_tab_whose_file_goes_leaves_the_row_and_is_not_reopened() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        let agents = id_of(&mut columns, "AGENTS");
        let path = columns.workspace.path_of(&agents).expect("a path");
        columns.open_home();
        press(&mut columns, "Claude Code");
        columns.close_tab(0);
        fs::remove_file(path).expect("removed");
        columns.refresh().expect("refreshed");
        columns.reopen_closed_tab();
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        // The file in use goes: Home shows.
        let claude = id_of(&mut columns, "Claude Code");
        let path = columns.workspace.path_of(&claude).expect("a path");
        fs::remove_file(path).expect("removed");
        columns.refresh().expect("refreshed");
        assert_eq!((columns.tab_count(), columns.active_tab()), (0, None));
    }

    #[test]
    fn home_is_kept_for_the_next_launch_and_an_older_versions_home_tab_becomes_it() {
        let (root, metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_home();
        press(&mut columns, "Claude Code");
        columns.keep_tabs();
        assert_eq!(reopened(&root, &metadata).active_tab(), Some(1));
        columns.open_home();
        columns.keep_tabs();
        let mut again = reopened(&root, &metadata);
        assert_eq!((again.tab_count(), again.active_tab()), (2, None));
        // An older version kept Home as a tab that shows nothing, here between the two.
        again.keep_tabs();
        let file = metadata.path().join(TABS_FILE);
        let mut kept: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&file).expect("kept")).expect("read");
        kept.as_object_mut().expect("tabs").remove("home");
        let empty = serde_json::to_value(KeptTab::default()).expect("a tab");
        kept["tabs"].as_array_mut().expect("tabs").insert(1, empty);
        for (active, shows) in [(1, None), (2, Some(1)), (0, Some(0))] {
            kept["active"] = active.into();
            fs::write(&file, kept.to_string()).expect("written");
            let old = reopened(&root, &metadata);
            assert_eq!((old.tab_count(), old.active_tab()), (2, shows));
        }
    }

    #[test]
    fn a_page_opens_a_file_of_the_drive_in_front_only_while_the_person_is_in_it() {
        let (root, _metadata, mut columns) = columns();
        let links = root.path().join("Films").join("Links.html");
        fs::write(&links, b"hello").expect("written");
        columns.refresh().expect("refreshed");
        let at = columns.workspace.id_at(&links).expect("an id");
        assert!(columns.pin_widget(&at, None));
        let links = columns.workspace.path_of(&at).expect("a path");
        assert!(columns.open_from_page(&links, "/AGENTS.md", PageIn::Widget));
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert_eq!((columns.tab_count(), columns.active_tab()), (1, Some(0)));
        // Out of sight, being moved, outside the drive, a folder or nothing there: no.
        assert!(!columns.open_from_page(&links, "Links.html", PageIn::Widget));
        columns.open_home();
        for named in [
            "/../..",
            "/etc/hosts",
            "../../etc",
            "/Films",
            "gone.md",
            "/",
        ] {
            assert!(
                !columns.open_from_page(&links, named, PageIn::Widget),
                "{named}"
            );
        }
        columns.edit_widgets(true);
        assert!(!columns.open_from_page(&links, "/AGENTS.md", PageIn::Widget));
        columns.edit_widgets(false);
        assert!(columns.at_home());
        #[cfg(target_os = "macos")]
        {
            let letter = root.path().join("Letter.rtfd");
            fs::create_dir(&letter).expect("package");
            fs::write(letter.join("TXT.rtf"), b"{\\rtf1 A}").expect("its text");
            assert!(columns.open_from_page(&links, "/Letter.rtfd", PageIn::Widget));
            columns.close_tab(columns.active_tab().expect("its tab"));
            columns.open_home();
        }
        // From its folder, and from a tab that shows the page.
        assert!(!columns.open_from_page(&links, "../AGENTS.md", PageIn::Tab));
        assert!(columns.open_from_page(&links, "Links.html", PageIn::Widget));
        assert!(columns.open_from_page(&links, "../AGENTS.md", PageIn::Tab));
        assert_eq!(opened_title(&columns), Some("AGENTS"));
    }

    #[test]
    fn a_widget_opens_a_website_only_while_the_person_is_in_it() {
        let (root, _metadata, mut columns) = columns();
        let links = root.path().join("Links.html");
        fs::write(&links, b"hello").expect("written");
        columns.refresh().expect("refreshed");
        let at = columns.workspace.id_at(&links).expect("an id");
        assert!(columns.pin_widget(&at, None));
        let links = columns.workspace.path_of(&at).expect("a path");
        let site = "https://example.com/";
        assert!(columns.site_from_page(&links, site, PageIn::Widget));
        assert!(!columns.site_from_page(&links, "file:///etc/hosts", PageIn::Widget));
        columns.edit_widgets(true);
        assert!(!columns.site_from_page(&links, site, PageIn::Widget));
        columns.edit_widgets(false);
        // Out of sight; and a page in a tab never, though it may open files.
        assert!(columns.open_from_page(&links, "Links.html", PageIn::Widget));
        assert!(!columns.site_from_page(&links, site, PageIn::Widget));
        assert!(!columns.site_from_page(&links, site, PageIn::Tab));
    }

    #[test]
    fn only_the_last_twenty_closed_tabs_are_kept() {
        let (_root, _metadata, mut columns) = columns();
        for _ in 0..25 {
            press(&mut columns, "AGENTS");
            columns.close_tab(0);
        }
        let mut reopened = 0;
        while columns.can_reopen_closed_tab() {
            columns.reopen_closed_tab();
            reopened += 1;
        }
        assert_eq!(reopened, CLOSED_TABS_KEPT);
    }

    #[test]
    fn a_moved_tab_keeps_its_place_and_the_active_tab_stays_active() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        columns.open_home();
        press(&mut columns, "Claude Code");
        let session = columns.start_unshown_terminal(&Location::ROOT, "en");
        columns.show_in_tab(&session.expect("a session"));
        assert_eq!(
            (columns.tab_title(0), columns.active_tab()),
            ("AGENTS".to_owned(), Some(2))
        );

        // The first tab carried to the end: the active third tab is now second.
        columns.move_tab(0, 2);
        assert_eq!(
            (0..3).map(|tab| columns.tab_title(tab)).collect::<Vec<_>>(),
            ["Claude Code", "Terminal", "AGENTS"]
        );
        assert_eq!(columns.active_tab(), Some(1));
        assert_eq!(
            opened_title(&columns),
            Some("Terminal"),
            "the active tab is still the session's"
        );

        // The active tab carried to the front goes on being active, its file with it.
        columns.select_tab(2);
        columns.move_tab(2, 0);
        assert_eq!(
            (columns.tab_title(0), columns.active_tab()),
            ("AGENTS".to_owned(), Some(0))
        );
        assert_eq!(opened_title(&columns), Some("AGENTS"));

        // A tab carried past the active one from its right moves the active one right.
        columns.move_tab(2, 0);
        assert_eq!(columns.active_tab(), Some(1));
        let revision = columns.revision();
        columns.move_tab(1, 1);
        columns.move_tab(0, 3);
        assert_eq!(
            columns.revision(),
            revision,
            "a move to nowhere changes nothing"
        );
    }

    #[test]
    fn file_operations_show_in_the_tree_at_once() {
        let (root, _metadata, mut columns) = columns();
        columns.create_folder("en").expect("create");
        assert_eq!(
            listed(&mut columns),
            ["AGENTS", "Claude Code", "Films", "New folder"]
        );
        assert_eq!(
            chosen_titles(&columns),
            ["New folder"],
            "ready for its name to be typed over"
        );
        assert!(columns.opened().is_none(), "a folder shows nothing");
        // Another is numbered, as Finder numbers them.
        columns.create_folder("en").expect("create");
        assert!(root.path().join("New folder 2").is_dir());

        let page = id_of(&mut columns, "AGENTS");
        columns.rename_id(&page, "Rules").expect("rename");
        assert!(root.path().join("Rules.md").exists());
        assert_eq!(
            listed(&mut columns),
            [
                "Claude Code",
                "Films",
                "New folder",
                "New folder 2",
                "Rules"
            ]
        );
    }

    #[test]
    fn a_new_page_is_made_in_the_folder_the_menu_was_opened_in_and_shown() {
        let (root, _metadata, mut columns) = columns();
        // From the empty space: in the drive's own folder.
        columns.context_rows(None);
        let page = columns.create_page("en").expect("page");
        assert!(root.path().join("Untitled.md").exists());
        let opened = columns.opened().expect("it shows beside the sidebar");
        assert_eq!((opened.kind, opened.id.as_str()), (EntryKind::Page, &*page));
        listed(&mut columns);
        assert_eq!(chosen_titles(&columns), ["Untitled"]);
        // From a row inside a folder opened in place: in that folder.
        toggle(&mut columns, "Films");
        let clip = row_of(&mut columns, "cut.mp4");
        columns.context_rows(Some(clip));
        columns.create_page("en").expect("page");
        assert!(root.path().join("Films").join("Untitled.md").exists());
        columns.create_folder("en").expect("folder");
        assert!(root.path().join("Films").join("New folder").is_dir());
    }

    #[test]
    fn a_tab_that_shows_a_session_is_known_as_one() {
        let (_root, _metadata, mut columns) = columns();
        columns.create_page("en").expect("page");
        assert_eq!(
            columns.tab_terminal(columns.active),
            None,
            "a page is no session"
        );
        columns.start_terminal("en").expect("a session");
        assert_eq!(
            columns
                .tab_terminal(columns.active)
                .map(|opened| opened.title.as_str()),
            Some("Terminal")
        );
    }

    #[test]
    fn a_file_shown_from_anywhere_takes_its_own_tab_and_keeps_it() {
        let (root, _metadata, mut columns) = columns();
        fs::write(
            root.path().join("Films").join("Shots").join("Codex.md"),
            "# Codex\n",
        )
        .expect("page");
        columns.refresh().expect("refresh");
        let shots = fs::canonicalize(root.path().join("Films").join("Shots")).expect("path");
        let folder = columns.workspace().location_at(&shots).expect("folder");
        let id = columns
            .workspace()
            .all_contents(&folder)
            .expect("contents")
            .into_iter()
            .find(|entry| entry.title == "Codex")
            .expect("listed")
            .id;
        let placed = columns.workspace().place_of(&id).expect("placed");
        assert_eq!(placed.title, "Codex");
        assert_eq!(placed.folder, folder);
        assert_eq!(
            placed
                .folders
                .iter()
                .skip(1)
                .map(|crumb| crumb.title.as_str())
                .collect::<Vec<_>>(),
            ["Films", "Shots"]
        );

        // A second tab opens showing the file, and the tree opens the folders it is in.
        let shown =
            |columns: &Columns, tab: usize| columns.tab_file(tab).map(|opened| opened.id.clone());
        press(&mut columns, "AGENTS");
        let first = shown(&columns, 0);
        columns.show_in_tab(&id);
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
        assert_eq!(shown(&columns, 1), Some(id.clone()));
        assert_eq!(shown(&columns, 0), first, "the first tab stays");
        assert_eq!(
            listed(&mut columns),
            [
                "AGENTS",
                "Claude Code",
                "Films",
                "cut.mp4",
                "Shots",
                "Codex"
            ]
        );
        assert_eq!(chosen_titles(&columns), ["Codex"]);
        // Shown again from the first tab, its own tab is chosen; no third opens.
        columns.select_tab(0);
        columns.show_in_tab(&id);
        assert_eq!((columns.tab_count(), columns.active_tab()), (2, Some(1)));
    }

    #[test]
    fn a_folder_is_the_trees_and_takes_no_tab() {
        let (_root, _metadata, mut columns) = columns();
        let films = id_of(&mut columns, "Films");
        columns.show_in_tab(&films);
        assert_eq!(columns.tab_count(), 0, "no tab shows a folder");
        columns.show_in_tab("gone");
        assert_eq!(columns.tab_count(), 0);
        assert!(columns.opened().is_none());
    }

    #[test]
    fn a_drop_of_files_already_in_the_folder_leaves_them_as_they_are() {
        let (root, _metadata, mut columns) = columns();
        // The drive's own files dragged out and let go over their own folder: nothing happens.
        columns
            .import_dropped(&[root.path().join("AGENTS.md"), root.path().join("Films")])
            .expect("dropped back");
        assert_eq!(listed(&mut columns), ["AGENTS", "Claude Code", "Films"]);
        // With a file from another folder of the drive, only that one is copied in.
        columns
            .import_dropped(&[
                root.path().join("AGENTS.md"),
                root.path().join("Films").join("cut.mp4"),
            ])
            .expect("dropped");
        assert_eq!(
            listed(&mut columns),
            ["AGENTS", "Claude Code", "cut.mp4", "Films"]
        );
        assert!(root.path().join("Films").join("cut.mp4").exists());
        assert!(!root.path().join("AGENTS 2.md").exists());
    }

    #[test]
    fn files_are_imported_moved_and_trashed_by_id() {
        let (root, _metadata, mut columns) = columns();
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("cut.mp4"), b"new").expect("source");
        fs::write(outside.path().join("AGENTS.md"), b"other").expect("source");
        columns
            .import(
                &Location::ROOT,
                &[
                    outside.path().join("cut.mp4"),
                    outside.path().join("AGENTS.md"),
                ],
            )
            .expect("import");
        assert_eq!(
            fs::read(root.path().join("AGENTS 2.md")).expect("numbered"),
            b"other"
        );
        // Listed by file name: "AGENTS 2.md" sorts before "AGENTS.md".
        assert_eq!(
            listed(&mut columns),
            ["AGENTS 2", "AGENTS", "Claude Code", "cut.mp4", "Films"]
        );

        let (page, clip, films) = (
            id_of(&mut columns, "AGENTS"),
            id_of(&mut columns, "cut.mp4"),
            id_of(&mut columns, "Films"),
        );
        // A group that holds the folder it is dropped on stays where it is; the page alone
        // goes in.
        columns
            .list_drop(&[page.clone(), films.clone()], Some(&films))
            .expect("refused quietly");
        assert!(root.path().join("AGENTS.md").exists());
        columns.list_drop(&[page], Some(&films)).expect("move");
        assert!(root.path().join("Films").join("AGENTS.md").exists());
        assert!(root.path().join("Films").is_dir());

        // Nothing can be trashed until the platform says how.
        assert!(columns.trash(&[clip]).is_err());
    }

    #[test]
    fn each_drive_change_made_here_is_undone_and_redone() {
        let (root, _metadata, mut columns) = columns();
        let bin = tempfile::tempdir_in(root.path().parent().expect("tmp")).expect("bin");
        columns
            .workspace()
            .set_trash(crate::workspace::trash_into(bin.path().to_path_buf()));
        let at = |name: &str| root.path().join(name);
        let page = id_of(&mut columns, "AGENTS");
        let films = id_of(&mut columns, "Films");
        assert!(columns.undo().is_none(), "nothing made yet");

        // A rename.
        columns.rename_id(&page, "Rules").expect("rename");
        assert!(at("Rules.md").exists() && !at("AGENTS.md").exists());
        columns.undo().expect("a change").expect("undo");
        assert!(at("AGENTS.md").exists() && !at("Rules.md").exists());
        columns.redo().expect("a change").expect("redo");
        assert!(at("Rules.md").exists());
        columns.undo().expect("a change").expect("undo again");
        assert_eq!(id_of(&mut columns, "AGENTS"), page, "the file keeps its id");

        // A move by a drag.
        columns
            .list_drop(std::slice::from_ref(&page), Some(&films))
            .expect("move");
        assert!(at("Films/AGENTS.md").exists());
        columns.undo().expect("a change").expect("undo");
        assert!(at("AGENTS.md").exists() && !at("Films/AGENTS.md").exists());
        columns.redo().expect("a change").expect("redo");
        assert!(at("Films/AGENTS.md").exists());
        columns.undo().expect("a change").expect("undo again");

        // Files copied in: undone, the copy goes to the trash; redone, it comes back.
        let outside = tempfile::tempdir().expect("outside");
        fs::create_dir(outside.path().join("Album")).expect("album");
        fs::write(outside.path().join("Album/shot.png"), b"png").expect("shot");
        columns
            .import(&Location::ROOT, &[outside.path().join("Album")])
            .expect("import");
        assert!(at("Album/shot.png").exists());
        columns.undo().expect("a change").expect("undo");
        assert!(!at("Album").exists() && bin.path().join("Album/shot.png").exists());
        columns.redo().expect("a change").expect("redo");
        assert_eq!(fs::read(at("Album/shot.png")).expect("back"), b"png");
        assert!(!bin.path().join("Album").exists());

        // A duplicate, beside its file.
        columns
            .duplicate(std::slice::from_ref(&page))
            .expect("duplicate");
        assert!(at("AGENTS 2.md").exists());
        columns.undo().expect("a change").expect("undo");
        assert!(!at("AGENTS 2.md").exists());

        // A move to the trash comes back with its id.
        columns.trash(std::slice::from_ref(&page)).expect("trash");
        assert!(!at("AGENTS.md").exists() && bin.path().join("AGENTS.md").exists());
        columns.undo().expect("a change").expect("undo");
        assert!(at("AGENTS.md").exists() && !bin.path().join("AGENTS.md").exists());
        let kept = columns.workspace().root().join("AGENTS.md");
        assert_eq!(columns.workspace().path_of(&page).expect("kept"), kept);
        columns.redo().expect("a change").expect("redo");
        assert!(!at("AGENTS.md").exists());
        columns.undo().expect("a change").expect("undo again");

        // What is left, the copy in, is undone too: the drive is as it started.
        while let Some(undone) = columns.undo() {
            undone.expect("undo");
        }
        assert_eq!(listed(&mut columns), ["AGENTS", "Claude Code", "Films"]);
    }

    #[test]
    fn a_change_whose_file_moved_since_refuses_and_is_let_go() {
        let (root, _metadata, mut columns) = columns();
        let page = id_of(&mut columns, "AGENTS");
        columns.rename_id(&page, "Rules").expect("rename");
        // An agent, or another app, moves the file on.
        fs::rename(root.path().join("Rules.md"), root.path().join("Moved.md")).expect("move");
        let refused = columns.undo().expect("a change").expect_err("refused");
        assert_eq!(
            refused.to_string(),
            "“Rules.md” has moved or gone since, so this can’t be undone"
        );
        assert!(columns.undo().is_none(), "the change is let go");
        assert!(root.path().join("Moved.md").exists());

        // A redo whose place has been taken since.
        let clip = id_of(&mut columns, "Claude Code");
        columns.rename_id(&clip, "Codex").expect("rename");
        columns.undo().expect("a change").expect("undo");
        fs::write(root.path().join("Codex"), b"x").expect("taken");
        let refused = columns.redo().expect("a change").expect_err("refused");
        assert_eq!(
            refused.to_string(),
            "“Codex” has moved or gone since, so this can’t be redone"
        );
        assert!(columns.redo().is_none());
    }

    #[test]
    fn a_compressed_archive_lands_beside_its_files_and_is_undone_to_the_trash() {
        let (root, _metadata, mut columns) = columns();
        let bin = tempfile::tempdir_in(root.path().parent().expect("tmp")).expect("bin");
        columns
            .workspace()
            .set_trash(crate::workspace::trash_into(bin.path().to_path_buf()));
        let films = id_of(&mut columns, "Films");
        let page = id_of(&mut columns, "AGENTS");
        let drive = columns.workspace().root().to_path_buf();
        let plan = columns
            .plan_compress(std::slice::from_ref(&films), "en")
            .expect("allowed")
            .expect("a plan");
        assert_eq!(
            (plan.directory.as_path(), plan.name.as_str()),
            (drive.as_path(), "Films.zip")
        );
        let several = columns
            .plan_compress(&[page, films], "en")
            .expect("allowed")
            .expect("a plan");
        assert_eq!(several.name, "Archive.zip");
        assert!(columns
            .plan_compress(&["gone".to_owned()], "en")
            .expect("nothing to refuse")
            .is_none());

        let archive = plan.run().expect("compressed");
        assert_eq!(archive, drive.join("Films.zip"));
        columns.record_made(archive.clone()).expect("kept");
        assert!(listed(&mut columns).contains(&"Films.zip".to_owned()));
        columns.undo().expect("a change").expect("undo");
        assert!(!archive.exists() && bin.path().join("Films.zip").exists());
        columns.redo().expect("a change").expect("redo");
        assert!(archive.exists());

        // An archive written while another drive opened is not kept to undo here.
        let elsewhere = tempfile::tempdir().expect("elsewhere");
        columns
            .record_made(elsewhere.path().join("Films.zip"))
            .expect("listed");
        columns
            .undo()
            .expect("a change")
            .expect("the redone archive");
        assert!(!archive.exists());
    }

    #[test]
    fn a_trash_the_platform_cannot_place_is_not_kept_to_undo() {
        let (root, _metadata, mut columns) = columns();
        let bin = tempfile::tempdir().expect("bin");
        let into = bin.path().to_path_buf();
        // A trash that moves files but cannot say where.
        columns.workspace().set_trash(Box::new(move |path| {
            fs::rename(path, into.join(path.file_name().expect("a name")))?;
            Ok(None)
        }));
        let page = id_of(&mut columns, "AGENTS");
        columns.trash(std::slice::from_ref(&page)).expect("trash");
        assert!(bin.path().join("AGENTS.md").exists());
        assert!(columns.undo().is_none(), "nothing to undo");

        // A copy is undone into that trash, and then cannot come back.
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("note.txt"), b"x").expect("note");
        columns
            .import(&Location::ROOT, &[outside.path().join("note.txt")])
            .expect("import");
        columns.undo().expect("a change").expect("undo");
        assert!(!root.path().join("note.txt").exists());
        assert!(columns.redo().is_none(), "nothing to redo");
    }

    #[test]
    fn a_paste_or_a_drop_from_outside_lands_in_the_folder_the_selection_shares() {
        let (root, _metadata, mut columns) = columns();
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("note.txt"), b"x").expect("note");
        fs::write(outside.path().join("more.txt"), b"x").expect("more");
        let note = [outside.path().join("note.txt")];
        let more = [outside.path().join("more.txt")];
        // Files selected inside a folder opened in place: that folder.
        toggle(&mut columns, "Films");
        press(&mut columns, "cut.mp4");
        columns.paste(&note).expect("paste");
        assert!(root.path().join("Films/note.txt").exists());
        press(&mut columns, "cut.mp4");
        columns.import_dropped(&more).expect("drop");
        assert!(root.path().join("Films/more.txt").exists());
        // A file of the drive's own folder, or nothing, selected: the drive's own.
        press(&mut columns, "AGENTS");
        columns.paste(&note).expect("paste");
        assert!(root.path().join("note.txt").exists());
        columns.press_row(None, Mode::Replace).expect("nothing");
        columns.import_dropped(&more).expect("drop");
        assert!(root.path().join("more.txt").exists());
    }

    #[test]
    fn a_rename_is_trimmed_and_leaves_an_unchanged_or_blank_name_alone() {
        assert_eq!(renamed_title("cut", "  final cut \n"), Some("final cut"));
        assert_eq!(renamed_title("cut", " cut "), None);
        assert_eq!(renamed_title("cut", " \t "), None);
        let (root, _metadata, mut columns) = columns();
        let page = id_of(&mut columns, "AGENTS");
        columns.rename_id(&page, "  AGENTS ").expect("same name");
        columns.rename_id(&page, "   ").expect("blank");
        assert!(root.path().join("AGENTS.md").exists());
        columns.rename_id(&page, " Rules ").expect("rename");
        assert!(root.path().join("Rules.md").exists());
        columns.rename_id("gone", "Anything").expect("left alone");
    }

    #[test]
    fn a_drag_in_the_tree_lands_in_a_folder_or_the_drives_own() {
        let (root, _metadata, mut columns) = columns();
        toggle(&mut columns, "Films");
        let (films, page) = (id_of(&mut columns, "Films"), id_of(&mut columns, "AGENTS"));
        let shots = id_of(&mut columns, "Shots");
        let clip = vec![id_of(&mut columns, "cut.mp4")];
        assert!(columns.list_drop_takes(&clip, Some(&shots)));
        assert!(columns.list_drop_takes(&clip, None), "the empty space");
        assert!(
            !columns.list_drop_takes(&clip, Some(&films)),
            "the folder it is in"
        );
        assert!(
            !columns.list_drop_takes(std::slice::from_ref(&films), Some(&shots)),
            "never into itself"
        );
        assert!(
            !columns.list_drop_takes(std::slice::from_ref(&films), Some(&films)),
            "nor onto itself"
        );
        assert!(!columns.list_drop_takes(std::slice::from_ref(&page), None));
        assert!(!columns.list_drop_takes(&["gone".to_owned()], Some(&films)));

        columns
            .list_drop(&clip, None)
            .expect("to the drive's folder");
        assert!(root.path().join("cut.mp4").exists());
        assert_eq!(
            listed(&mut columns),
            ["AGENTS", "Claude Code", "cut.mp4", "Films", "Shots"],
            "Films stays open"
        );
        columns
            .list_drop(&[page], Some(&shots))
            .expect("into Shots");
        assert!(root
            .path()
            .join("Films")
            .join("Shots")
            .join("AGENTS.md")
            .exists());
    }

    #[test]
    fn left_and_right_open_close_and_walk_the_folders_of_the_tree() {
        let (_root, _metadata, mut columns) = columns();
        let films = id_of(&mut columns, "Films");
        assert_eq!(
            list_expand_step(&columns.list_rows(), 2),
            ListStep::Toggle(films.clone())
        );
        assert_eq!(
            list_expand_step(&columns.list_rows(), 0),
            ListStep::Stay,
            "a page opens nothing"
        );
        assert_eq!(list_collapse_step(&columns.list_rows(), 0), ListStep::Stay);
        columns.toggle_expanded(&films);
        let rows = columns.list_rows();
        assert_eq!(
            list_expand_step(&rows, 2),
            ListStep::Focus(3),
            "an open folder: its first row"
        );
        assert_eq!(
            list_collapse_step(&rows, 4),
            ListStep::Focus(2),
            "a row inside: its folder's row"
        );
        assert_eq!(list_collapse_step(&rows, 2), ListStep::Toggle(films));
        let shots = rows[4].entry.id.clone();
        columns.toggle_expanded(&shots);
        let rows = columns.list_rows();
        assert_eq!(
            list_expand_step(&rows, 4),
            ListStep::Stay,
            "an empty open folder has no first row"
        );
        assert_eq!(
            list_expand_step(&rows, 5),
            ListStep::Stay,
            "its placeholder is no folder"
        );
        assert_eq!(list_collapse_step(&rows, 5), ListStep::Focus(4));
        assert_eq!(list_expand_step(&rows, 99), ListStep::Stay);
    }

    #[test]
    fn a_tab_is_the_same_tab_wherever_it_sits_and_whatever_it_shows() {
        let (_root, _metadata, mut columns) = columns();
        let home = columns.active_tab_id();
        press(&mut columns, "AGENTS");
        let first = columns.active_tab_id();
        press(&mut columns, "Claude Code");
        assert_eq!(columns.active_tab_id(), first, "another file, the same tab");
        columns.open_home();
        assert_eq!(columns.active_tab_id(), home, "Home is always the same");
        press(&mut columns, "AGENTS");
        let second = columns.active_tab_id();
        columns.open_settings_tab();
        let third = columns.active_tab_id();
        assert!(home != first && first != second && second != third && first != third);

        // A tab before the active one closes: the active tab moves along the row, and is
        // still the third one opened.
        columns.close_tab(0);
        assert_eq!(
            (columns.active_tab(), columns.active_tab_id()),
            (Some(1), third)
        );
        // The active tab closes: its neighbour is active.
        columns.close_tab(1);
        assert_eq!(
            (columns.active_tab(), columns.active_tab_id()),
            (Some(0), second)
        );
        // A tab opened later is never given a closed tab's id.
        columns.open_settings_tab();
        let fourth = columns.active_tab_id();
        assert!(fourth != first && fourth != third);
        columns.select_tab(0);
        assert_eq!(columns.active_tab_id(), second);
    }

    #[test]
    fn the_tree_and_tab_share_an_icon_across_a_rename_and_undo() {
        use crate::glyph::Glyph;
        use crate::settings::icons::Change;
        let (root, metadata, mut columns) = columns();
        let file = metadata.path().join("settings.json");
        columns.workspace.load_icons(&file);
        fs::write(root.path().join("Apps.html"), "hello").expect("apps");
        columns.refresh().expect("list");
        let id = id_of(&mut columns, "Apps.html");
        press(&mut columns, "Apps.html");
        assert_eq!(columns.tab_glyph(0), Glyph::SquaresFour);
        columns
            .workspace
            .set_icon(&id, Change::Item(Some(Glyph::Gamepad)), "en")
            .expect("icon");
        columns.rename_id(&id, "Arcade.html").expect("rename");
        let row = row_of(&mut columns, "Arcade.html");
        assert_eq!(columns.list_rows()[row].icon, Some(Glyph::Gamepad));
        assert_eq!(columns.tab_glyph(0), Glyph::Gamepad);
        columns.undo().expect("undo").expect("rename back");
        let mut again = reopened(&root, &metadata);
        again.workspace.load_icons(&file);
        let row = row_of(&mut again, "Apps.html");
        assert_eq!(again.list_rows()[row].icon, Some(Glyph::Gamepad));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_icon_for_all_apps_is_set_for_apps_and_not_for_every_folder() {
        use crate::glyph::Glyph;
        use crate::settings::icons::Change;
        let (root, metadata, mut columns) = columns();
        columns
            .workspace
            .load_icons(&metadata.path().join("settings.json"));
        // An app is a folder on disk that the tree lists as a file, as Finder does.
        fs::create_dir_all(root.path().join("Tool.app/Contents")).expect("app");
        fs::create_dir(root.path().join("Plain")).expect("folder");
        columns.refresh().expect("list");
        let app = id_of(&mut columns, "Tool.app");
        columns
            .workspace
            .set_icon(&app, Change::Default(Some(Glyph::Gamepad)), "en")
            .expect("icon");
        columns.refresh().expect("list again");
        let icon = |columns: &mut Columns, name| {
            let row = row_of(columns, name);
            columns.list_rows()[row].icon
        };
        assert_eq!(icon(&mut columns, "Tool.app"), Some(Glyph::Gamepad));
        assert_ne!(icon(&mut columns, "Plain"), Some(Glyph::Gamepad));
    }

    #[test]
    fn a_tab_is_marked_for_what_it_holds() {
        use crate::list::Glyph;
        let (_root, _metadata, mut columns) = columns();
        // A page's tab shows a sheet with lines; any other file's, a plain sheet; a
        // session's, a terminal window.
        press(&mut columns, "AGENTS");
        assert_eq!(columns.tab_glyph(0), Glyph::FileText);
        press(&mut columns, "Claude Code");
        assert_eq!(columns.tab_glyph(0), Glyph::File);
        columns.start_terminal("en").expect("a session");
        assert_eq!(columns.tab_glyph(0), Glyph::TerminalWindow);
    }

    #[test]
    fn a_tab_keeps_a_file_another_program_saved_over() {
        let (root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        assert_eq!(opened_title(&columns), Some("AGENTS"));

        // Saved as editors and agents save: a new file written beside it, then put in its place.
        let staged = root.path().join("AGENTS.md.tmp");
        fs::write(&staged, b"saved again").expect("staged");
        fs::rename(&staged, root.path().join("AGENTS.md")).expect("replace");
        columns.refresh().expect("refresh");
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert_eq!(chosen_titles(&columns), ["AGENTS"]);
    }

    #[test]
    fn expanded_folders_follow_refresh_reopening_and_an_external_open() {
        let (root, _metadata, mut columns) = columns();
        let films = root.path().join("Films");
        let shots = films.join("Shots");
        toggle(&mut columns, "Films");
        toggle(&mut columns, "Shots");
        assert!(listed(&mut columns).contains(&"Empty folder".into()));

        let file = shots.join("take.txt");
        fs::write(&file, "one").expect("new file");
        columns.refresh().expect("refresh");
        press(&mut columns, "take.txt");
        assert_eq!(opened_title(&columns), Some("take.txt"));

        toggle(&mut columns, "Films");
        fs::write(shots.join("two.txt"), "two").expect("new file");
        toggle(&mut columns, "Films");
        assert!(listed(&mut columns).contains(&"two.txt".into()));

        let latest = shots.join("three.txt");
        fs::write(&latest, "three").expect("new file");
        columns
            .go_to_path(&latest)
            .expect("open before watch event");
        assert!(listed(&mut columns).contains(&"three.txt".into()));
        assert_eq!(opened_title(&columns), Some("three.txt"));
    }

    #[test]
    fn refreshing_keeps_the_selection_and_closes_what_has_gone() {
        let (root, _metadata, mut columns) = columns();
        toggle(&mut columns, "Films");
        press(&mut columns, "cut.mp4");
        fs::write(root.path().join("A new file.txt"), b"x").expect("new file");
        columns.refresh().expect("refresh");
        assert_eq!(
            listed(&mut columns),
            [
                "A new file.txt",
                "AGENTS",
                "Claude Code",
                "Films",
                "cut.mp4",
                "Shots"
            ]
        );
        assert_eq!(chosen_titles(&columns), ["cut.mp4"]);
        assert_eq!(opened_title(&columns), Some("cut.mp4"));

        // Renamed by another program, the tab calls it by its new name.
        fs::rename(
            root.path().join("Films").join("cut.mp4"),
            root.path().join("Films").join("final.mp4"),
        )
        .expect("renamed");
        columns.refresh().expect("refresh");
        assert_eq!(opened_title(&columns), Some("final.mp4"));

        fs::remove_dir_all(root.path().join("Films")).expect("remove");
        columns.refresh().expect("refresh");
        assert_eq!(
            listed(&mut columns),
            ["A new file.txt", "AGENTS", "Claude Code"]
        );
        assert!(chosen_titles(&columns).is_empty());
        assert!(columns.opened().is_none());
    }

    #[test]
    fn a_pick_up_selects_without_showing_anything() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        // A row outside the selection is carried alone, and the tab stays as it is.
        let other = row_of(&mut columns, "Claude Code");
        assert_eq!(columns.pick_up_rows(other), [other]);
        assert_eq!(chosen_titles(&columns), ["Claude Code"]);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        // A row of the group carries the group.
        press_also(&mut columns, "Films");
        assert_eq!(columns.pick_up_rows(other), [1, 2]);
        assert_eq!(chosen_titles(&columns), ["Claude Code", "Films"]);
    }

    #[test]
    fn one_file_the_system_keeps_in_place_stops_the_drag() {
        let (_root, _metadata, mut columns) = columns();
        press(&mut columns, "AGENTS");
        press_also(&mut columns, "Claude Code");
        columns.shown[1].movable = false;
        assert!(
            columns.pick_up_rows(0).is_empty(),
            "the group holds a kept file"
        );
        assert!(columns.pick_up_rows(1).is_empty());
        assert_eq!(columns.pick_up_rows(2), [2], "another row goes alone");
        assert_eq!(columns.rename_row(), Some(2));
        columns
            .press_row(Some(1), Mode::Replace)
            .expect("the kept file");
        assert_eq!(columns.rename_row(), None, "a kept file is not renamed");
    }

    #[test]
    fn keys_move_the_selection_and_show_the_one_file_selected() {
        let (_root, _metadata, mut columns) = columns();
        listed(&mut columns);
        assert_eq!(
            columns.step_rows(Direction::Next, false).expect("down"),
            Some(0)
        );
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        assert_eq!(
            columns
                .step_rows(Direction::Next, true)
                .expect("shift down"),
            Some(1)
        );
        assert_eq!(chosen_titles(&columns), ["AGENTS", "Claude Code"]);
        assert_eq!(
            opened_title(&columns),
            Some("AGENTS"),
            "a group shows nothing new"
        );
        columns.select_all_rows().expect("all");
        assert_eq!(columns.selection().rows, [0, 1, 2]);
        columns.clear_rows().expect("escape");
        assert!(columns.selection().rows.is_empty());
        assert_eq!(
            opened_title(&columns),
            Some("AGENTS"),
            "what the tab shows stays"
        );
        // Typing a name selects the row it starts; a folder is selected and shows nothing.
        let now = std::time::Instant::now();
        assert_eq!(columns.type_ahead('f', now).expect("typed"), Some(2));
        assert_eq!(chosen_titles(&columns), ["Films"]);
        assert_eq!(opened_title(&columns), Some("AGENTS"));
        // The row the keys act from, alone.
        columns.focus_row(1).expect("Claude Code");
        assert_eq!(opened_title(&columns), Some("Claude Code"));
        columns.focus_row(99).expect("past the rows");
        assert_eq!(chosen_titles(&columns), ["Claude Code"]);
    }

    #[test]
    fn typing_a_name_selects_the_first_row_it_starts_and_passes_over_a_placeholder() {
        use std::time::{Duration, Instant};
        let (_root, _metadata, mut columns) = columns();
        toggle(&mut columns, "Films");
        toggle(&mut columns, "Shots");
        assert_eq!(
            listed(&mut columns),
            [
                "AGENTS",
                "Claude Code",
                "Films",
                "cut.mp4",
                "Shots",
                "Empty folder"
            ]
        );
        let start = Instant::now();
        assert_eq!(columns.type_ahead('C', start).expect("c"), Some(1));
        // Letters typed together make one name, letters' case aside.
        assert_eq!(
            columns
                .type_ahead('U', start + Duration::from_millis(300))
                .expect("cu"),
            Some(3)
        );
        assert_eq!(chosen_titles(&columns), ["cut.mp4"]);
        assert_eq!(opened_title(&columns), Some("cut.mp4"));
        // The placeholder's words are no name; no name keeps the selection as it was.
        assert_eq!(
            columns
                .type_ahead('e', start + Duration::from_secs(2))
                .expect("e"),
            None
        );
        assert_eq!(columns.selection().rows, [3]);
        // A second later the letters start a name of their own.
        assert_eq!(
            columns
                .type_ahead('s', start + Duration::from_secs(4))
                .expect("s"),
            Some(4)
        );
    }

    #[test]
    fn a_command_of_the_menu_bar_acts_in_the_folder_a_new_session_starts_in() {
        let (root, _metadata, mut columns) = columns();
        // Nothing selected: the drive's own folder, whatever a right click named before.
        toggle(&mut columns, "Films");
        let clip = row_of(&mut columns, "cut.mp4");
        columns.context_rows(Some(clip));
        columns.press_row(Some(clip), Mode::Toggle).expect("none");
        assert!(columns.selected_ids().is_empty());
        columns.act_where_worked();
        assert_eq!(columns.command_folder(), Location::ROOT);
        // A folder selected alone: inside it.
        press(&mut columns, "Films");
        columns.act_where_worked();
        columns.create_page("en").expect("page");
        assert!(root.path().join("Films").join("Untitled.md").exists());
        // The new page is selected there: what is made next is made beside it.
        listed(&mut columns);
        assert_eq!(chosen_titles(&columns), ["Untitled"]);
        columns.act_where_worked();
        columns.create_folder("en").expect("folder");
        assert!(root.path().join("Films").join("New folder").is_dir());
        // Files that share no folder: the drive's own.
        let page = row_of(&mut columns, "Untitled");
        columns.press_row(Some(page), Mode::Replace).expect("page");
        let top = row_of(&mut columns, "AGENTS");
        columns.press_row(Some(top), Mode::Toggle).expect("both");
        columns.act_where_worked();
        assert_eq!(columns.command_folder(), Location::ROOT);
    }

    #[test]
    fn a_right_click_selects_the_row_alone_and_opens_nothing() {
        let (_root, _metadata, mut columns) = columns();
        listed(&mut columns);
        assert_eq!(columns.context_rows(Some(1)), [1]);
        assert!(columns.opened().is_none());
        assert_eq!(columns.selection().rows, [1]);
        columns.press_row(Some(2), Mode::Toggle).expect("group");
        assert_eq!(columns.context_rows(Some(2)), [1, 2], "in the group");
        // The empty space is about no file, and leaves the selection.
        assert!(columns.context_rows(None).is_empty());
        assert!(columns.context_rows(Some(99)).is_empty());
        assert_eq!(columns.selection().rows, [1, 2]);
    }

    #[test]
    fn the_trees_menu_acts_in_the_clicked_files_folder_on_the_files_selected_there() {
        let (_root, _metadata, mut columns) = columns();
        let films = id_of(&mut columns, "Films");
        columns.toggle_expanded(&films);
        assert_eq!(
            listed(&mut columns),
            ["AGENTS", "Claude Code", "Films", "cut.mp4", "Shots"]
        );
        let inside = Location {
            folder_id: Some(films.clone()),
        };
        columns.press_row(Some(0), Mode::Replace).expect("AGENTS");
        columns.press_row(Some(3), Mode::Toggle).expect("cut");
        columns.press_row(Some(4), Mode::Toggle).expect("Shots");
        // A row inside Films: the menu acts in Films, on the files selected there.
        assert_eq!(columns.context_rows(Some(4)), [3, 4]);
        assert_eq!(columns.command_folder(), inside);
        // The keys' commands act in the folder the selection shares, or else the drive's own.
        assert_eq!(columns.rename_row(), None, "three are selected");
        assert_eq!(columns.command_folder(), Location::ROOT);
        columns
            .press_row(Some(0), Mode::Toggle)
            .expect("AGENTS out");
        assert_eq!(
            columns.paste_folder(),
            inside,
            "a paste lands in the folder the selection shares"
        );
        // A row of the drive's own folder, or the empty space: the drive's own.
        assert_eq!(columns.context_rows(Some(1)), [1]);
        assert_eq!(columns.command_folder(), Location::ROOT);
        assert!(columns.context_rows(None).is_empty());
        assert_eq!(
            chosen_titles(&columns).len(),
            1,
            "the background menu selects nothing"
        );
    }

    #[test]
    fn the_trees_selection_holds_its_files_and_lets_go_of_a_placeholder() {
        let (root, _metadata, mut columns) = columns();
        toggle(&mut columns, "Films");
        toggle(&mut columns, "Shots");
        assert_eq!(
            listed(&mut columns),
            [
                "AGENTS",
                "Claude Code",
                "Films",
                "cut.mp4",
                "Shots",
                "Empty folder"
            ]
        );
        // ↓ walks onto the row standing in for Shots' files, as onto any row.
        columns.focus_row(4).expect("Shots");
        assert_eq!(
            columns.step_rows(Direction::Next, false).expect("down"),
            Some(5)
        );
        assert_eq!(
            columns.step_rows(Direction::Previous, true).expect("up"),
            Some(4)
        );
        assert_eq!(columns.rename_row(), Some(4), "the one folder among them");
        assert!(columns.pick_up_rows(5).is_empty(), "no file to carry");
        assert_eq!(
            columns.selected_ids(),
            [id_of(&mut columns, "Shots")],
            "a placeholder is no file"
        );
        // A re-listing keeps the files selected, by id, and lets the placeholder go.
        fs::write(root.path().join("0 first.txt"), b"x").expect("new file");
        columns.refresh().expect("refresh");
        assert_eq!(listed(&mut columns)[0], "0 first.txt");
        assert_eq!(columns.selection().rows, [5]);
        // A folder closed lets go of the files selected inside it.
        toggle(&mut columns, "Films");
        listed(&mut columns);
        assert!(columns.selection().rows.is_empty());
    }
}
