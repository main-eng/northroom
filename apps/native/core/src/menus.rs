//! Every menu the app shows, as data: the menu bar, the tray, and the tree's row and
//! background menus. Each entry has the id the shell passes back
//! when it is chosen (`menus::ffi::nr_menu_run`), its label, glyph, shortcut, whether it is
//! enabled, ticked, hidden or destructive, and its submenu. A system command (Services, Hide,
//! Full Screen…) carries a `Role` the platform performs itself.
//!
//! Labels come from the message catalogs (`strings`) in the interface language (English,
//! ADR-0001).

pub mod app;
pub mod computers;
pub mod ffi;
pub mod glide;
mod icons;
pub mod keys;
pub mod layout;
pub mod shortcuts;
pub mod slash;
pub mod text;
mod widgets;

use crate::columns::WidgetAction;
use crate::glyph::Glyph;
use crate::strings::{self, key, Key};
use crate::window::text_size::Step;

/// Shortcut modifier bits, numbered as `nr_rows_key` numbers them.
pub const COMMAND: u32 = crate::ffi::NR_HELD_COMMAND;
pub const CONTROL: u32 = crate::ffi::NR_HELD_CONTROL;
pub const OPTION: u32 = crate::ffi::NR_HELD_OPTION;
pub const SHIFT: u32 = crate::ffi::NR_HELD_SHIFT;

/// The delete key in a menu shortcut, shown as "Del".
pub const DELETE_KEY: char = '\u{7f}';

/// A menu entry's shortcut: the key's character and its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: char,
    pub held: u32,
}

/// What the keys held are called, in the order they are written.
const ON_A_MAC: [(u32, &str); 4] = [(COMMAND, "⌘"), (OPTION, "⌥"), (SHIFT, "⇧"), (CONTROL, "⌃")];
const ELSEWHERE: [(u32, &str); 4] = [
    (COMMAND, "Ctrl+"),
    (
        CONTROL,
        if cfg!(target_os = "windows") {
            "Win+"
        } else {
            "Super+"
        },
    ),
    (OPTION, "Alt+"),
    (SHIFT, "Shift+"),
];

impl Shortcut {
    pub const fn command(key: char) -> Self {
        Self { key, held: COMMAND }
    }

    pub const fn with(key: char, held: u32) -> Self {
        Self { key, held }
    }

    /// The shortcut as this system writes it, the key in capitals: `⌘⇧.` on a Mac, and
    /// `Ctrl+Shift+.` on Windows and Linux, where Control is what ⌘ is on a Mac. The delete key
    /// reads "Del".
    pub fn text(self) -> String {
        self.written(if cfg!(target_os = "macos") {
            &ON_A_MAC
        } else {
            &ELSEWHERE
        })
    }

    fn written(self, names: &[(u32, &str)]) -> String {
        if self.key == DELETE_KEY {
            return "Del".to_owned();
        }
        names
            .iter()
            .filter(|(bit, _)| self.held & bit != 0)
            .map(|(_, name)| (*name).to_owned())
            .chain([self.key.to_uppercase().to_string()])
            .collect()
    }
}

/// An entry's tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Off,
    On,
    /// Applies to some of the files: a dash.
    Mixed,
}

/// What kind of row an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Does something when chosen, or opens its submenu.
    Item,
    Separator,
    /// Non-interactive text: a heading, or why the items above are disabled.
    Label,
}

/// A command the platform performs itself, with its own key handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    None,
    About,
    /// The system's Services submenu, which the platform fills.
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteAndMatchStyle,
    Delete,
    SelectAll,
    StartSpeaking,
    StopSpeaking,
    FullScreen,
    Minimize,
    Zoom,
    BringAllToFront,
}

/// A top-level menu bar menu's role for the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRole {
    None,
    /// The app's own, by its name.
    App,
    /// What is done to text, which each text offers itself.
    Edit,
    /// The platform lists the open windows in it.
    Window,
    Help,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The id passed to `nr_menu_run` when chosen; empty for an inert entry.
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// The glyph before its label.
    pub icon: Option<Glyph>,
    /// Muted text on a second line under the item's label; empty for none.
    pub detail: String,
    /// The shortcut key (empty for none), its modifiers (`COMMAND`…), and the shortcut as written
    /// beside the label.
    pub key: String,
    pub held: u32,
    pub shortcut: String,
    pub enabled: bool,
    pub check: Check,
    /// Hidden, but its shortcut still works.
    pub hidden: bool,
    /// Drawn in the warning colour.
    pub destructive: bool,
    /// Choosing it keeps the menu open and redraws it.
    pub keeps_open: bool,
    pub role: Role,
    pub submenu: Option<Menu>,
    /// A scale the row is slid along, in place of a row for each step of it.
    pub slide: Option<Slide>,
    /// The entry id run by an X at the row's far end while the row is highlighted; a row of
    /// the new-session menu uses it to take the row off. Empty for no X.
    pub ends: String,
}

impl Entry {
    pub fn item(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: Kind::Item,
            title: title.into(),
            icon: None,
            detail: String::new(),
            key: String::new(),
            held: 0,
            shortcut: String::new(),
            enabled: true,
            check: Check::Off,
            hidden: false,
            destructive: false,
            keeps_open: false,
            role: Role::None,
            submenu: None,
            slide: None,
            ends: String::new(),
        }
    }

    /// A command the platform performs.
    pub fn system(role: Role, title: &str) -> Self {
        Self::system_named("", role, title)
    }

    /// A command the platform performs whose keys can be set (`shortcuts`), so it has an id.
    fn system_named(id: &str, role: Role, title: &str) -> Self {
        Self {
            role,
            ..Self::item(id, title)
        }
    }

    pub fn separator() -> Self {
        Self {
            kind: Kind::Separator,
            ..Self::item("", "")
        }
    }

    pub fn label(title: impl Into<String>) -> Self {
        Self {
            kind: Kind::Label,
            ..Self::item("", title)
        }
    }

    pub fn submenu(title: &str, menu: Menu) -> Self {
        Self {
            submenu: Some(menu),
            ..Self::item("", title)
        }
    }

    /// A row titled `title` that is slid along the steps of `slide`.
    pub fn sliding(title: &str, slide: Slide) -> Self {
        Self {
            slide: Some(slide),
            ..Self::item("", title)
        }
    }

    pub fn icon(mut self, icon: Glyph) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Says what the row is at now, muted at its far end, where another has its shortcut.
    pub fn at(mut self, now: impl Into<String>) -> Self {
        self.shortcut = now.into();
        self
    }

    /// Adds an X at the row's far end, shown while highlighted, that runs entry `id`.
    pub fn ending(mut self, id: impl Into<String>) -> Self {
        self.ends = id.into();
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn keys(mut self, shortcut: Shortcut) -> Self {
        self.key = shortcut.key.to_string();
        self.held = shortcut.held;
        self.shortcut = shortcut.text();
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn checked(mut self, check: Check) -> Self {
        self.check = check;
        self
    }

    pub fn ticked(self, on: bool) -> Self {
        self.checked(if on { Check::On } else { Check::Off })
    }

    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn keeps_open(mut self) -> Self {
        self.keeps_open = true;
        self
    }
}

/// A scale with a few steps on it, which a row lets the person slide along: how hard an agent
/// thinks. The menu stays open as it is slid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slide {
    /// Its steps from the least up: the id passed on as it is slid there, and its name.
    pub steps: Vec<(String, String)>,
    /// The step it is at. `None` while it is at something that is not on the scale.
    pub at: Option<usize>,
    /// What that is called.
    pub off: String,
}

impl Slide {
    /// What it is at now, as the row's far end says it.
    pub fn now(&self) -> &str {
        let step = self.at.and_then(|at| self.steps.get(at));
        step.map_or(&self.off, |(_, name)| name)
    }

    /// Every name `now` can give.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let steps = self.steps.iter().map(|(_, name)| name.as_str());
        steps.chain([self.off.as_str()])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: String,
    pub role: MenuRole,
    pub entries: Vec<Entry>,
    /// Minimum width; 0 to fit the rows.
    pub min_width: f64,
    /// Row indices that follow the row above with no gap.
    pub tight: Vec<usize>,
    /// Maximum height, beyond which rows scroll; 0 for no limit.
    pub max_height: f64,
    /// The size of glyphs before labels, and the gap from a glyph to its label.
    pub icon_size: f64,
    pub icon_gap: f64,
    /// Labels are small muted headings over the rows under them, and shortcuts are set in
    /// monospace, as in the page's block menu.
    pub quiet_labels: bool,
}

impl Menu {
    /// The menu, this one or a submenu, that holds entry `id`.
    pub fn holding(&self, id: &str) -> Option<&Menu> {
        if self.entries.iter().any(|entry| entry.id == id) {
            return Some(self);
        }
        self.entries
            .iter()
            .filter_map(|entry| entry.submenu.as_ref())
            .find_map(|submenu| submenu.holding(id))
    }

    pub fn new(title: &str, entries: Vec<Entry>) -> Self {
        let plain = crate::menus::layout::PLAIN;
        Self {
            title: title.to_owned(),
            role: MenuRole::None,
            entries,
            min_width: plain.min_width,
            tight: Vec::new(),
            max_height: plain.max_height,
            icon_size: plain.icon_size,
            icon_gap: plain.icon_gap,
            quiet_labels: plain.quiet_labels,
        }
    }

    fn playing(mut self, role: MenuRole) -> Self {
        self.role = role;
        self
    }

    pub(crate) fn wide(mut self, min_width: f64) -> Self {
        self.min_width = min_width;
        self
    }

    /// The entry with `id`, here or in a submenu.
    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find_map(|entry| {
            if !entry.id.is_empty() && entry.id == id {
                return Some(entry);
            }
            entry.submenu.as_ref().and_then(|menu| menu.find(id))
        })
    }
}

// MARK: The menu bar and the tray

/// The app state the menu bar depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarState<'a> {
    /// The update item's label and whether it is enabled (`update::controller::Status`).
    pub update_label: &'a str,
    pub update_enabled: bool,
    /// The drive is on screen: one is open and settings are not.
    pub folder_shows: bool,
    /// The drive can be changed; not in a check that names its own drive.
    pub drive_changeable: bool,
    /// The sidebar is hidden.
    pub sidebar_hidden: bool,
    pub widgets_hidden: Option<bool>,
    /// The widgets are being moved and sized by hand.
    pub widgets_edited: bool,
    /// What can be done with the active tab's live page.
    pub open_widget: Option<WidgetAction>,
    /// The open file is text with a view of its own, shown as its text (`true`) or in that
    /// view (`false`); `None` for any other file.
    pub shown_as_text: Option<bool>,
    /// Whether that text is what the file says about itself (a sound's tags, a font's names),
    /// which its view shows as a form and the menu calls its details.
    pub text_is_details: bool,
    /// The open file is a picture or a film that can be turned (`turn::Turns`).
    pub turns: bool,
    /// The active tab shows a web page (ADR-0028), with its address once it has one.
    pub web: Option<bool>,
    /// Open Location… can run: web tabs are shown here and a drive is open.
    pub locates: bool,
    /// What is paired with this computer, for the item that forgets one.
    pub phones: &'a [crate::remote::app::Paired],
    /// The rules of this computer let it link with others (`crate::rules`).
    pub links: bool,
    /// Whether this computer stays reachable while the app is closed; `None` with nothing paired
    /// that would reach it, or no way to.
    pub stays: Option<bool>,
    /// What the tree has selected, which the File menu's items act on.
    pub files: BarFiles<'a>,
    /// What the system does with selected words, for the Edit menu.
    pub sends: text::Sends,
    /// The desktop the File menu's labels are for (`Desktop::this`).
    pub desktop: Desktop,
    /// The interface language code for the labels.
    pub language: &'a str,
}

/// What the tree has selected, as the menu bar's File menu needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarFiles<'a> {
    /// How many files are selected.
    pub count: usize,
    /// The one selected file is a folder.
    pub folder: bool,
    /// The icons the one selected file can be given; `None` for several, or for none.
    pub icons: Option<&'a crate::settings::icons::Choice>,
}

/// What a forget-phone item's id starts with; the phone's key in hex follows.
const FORGET_PHONE_ID: &str = "forget-phone:";

/// The action of a menu bar or tray item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarCommand {
    CheckForUpdates,
    ShowSettings,
    /// Opens the settings file with the keys of every command in it (`shortcuts::Keys::listed`).
    EditShortcuts,
    /// Opens the system folder picker to choose another drive.
    ChooseDrive,
    /// Show the QR code a phone pairs with (ADR-0016).
    ConnectPhone,
    /// Ask for the machine to reach through SSH (ADR-0019).
    ConnectMachine,
    /// Forget the paired phone with this key, once confirmed.
    ForgetPhone(crate::remote::devices::Key),
    /// Stay reachable while the app is closed, or no longer.
    ToggleStay,
    ToggleSidebar,
    ToggleWidgets,
    /// Starts moving and sizing the widgets by hand, or ends it.
    EditWidgets,
    /// Runs one of the tree's commands on its selected files, chosen in the File menu
    /// (`FILE_ENTRY`).
    File(FolderCommand),
    Widget(WidgetAction),
    /// Shows the open file as its text, to type in, or in its own view again.
    ToggleSource,
    /// Turns the open picture or film a quarter turn, clockwise or not.
    Turn {
        clockwise: bool,
    },
    Reload,
    ToggleHiddenFiles,
    TogglePalette,
    Home,
    /// Makes a terminal in the folder on screen and opens it in a tab (`Columns::start_terminal`).
    StartTerminal,
    CloseTab,
    /// Reopens the most recently closed tab (`Columns::reopen_closed_tab`).
    ReopenClosedTab,
    /// Quits, confirming first while sessions are working or waiting (`quit_prompt`).
    Quit,
    Back,
    Forward,
    OpenDiagnosticLogs,
    /// Opens the acknowledgements the release carries (`acknowledgements::file`).
    OpenAcknowledgements,
    OpenHelp,
    ShowWindow,
    /// Goes to the next session waiting for the person (`sessions::next`).
    ShowNextSession,
    /// Gives the keys to the web page's address field, or opens a web tab (ADR-0028).
    OpenLocation,
    /// Opens the find field over the web page.
    FindInPage,
    /// Draws the web page in front a step larger or smaller or at its own size, or else the app
    /// (`text_size`).
    Zoom(Step),
    /// Opens the web page's address in the system's browser.
    OpenInBrowser,
    /// Has the system do something with the words selected in the view that has the keys.
    Send(text::Send),
}

/// Where Help → Northroom Help goes.
pub const HELP_ADDRESS: &str = "https://northroom.com";

/// ⌥⌘S hides or shows the sidebar, as in Finder.
pub const SIDEBAR_KEYS: Shortcut = Shortcut::with('s', COMMAND | OPTION);

/// ⌥⌘B puts the widgets away and brings them back.
const WIDGET_KEYS: Shortcut = Shortcut::with('b', COMMAND | OPTION);

/// ⌥⌘U shows a file's source, as it shows a page's in Safari.
pub const SOURCE_KEYS: Shortcut = Shortcut::with('u', COMMAND | OPTION);

/// ⌘L turns a picture left, as in Preview; ⌥⌘L turns it right, since ⌘R reloads.
pub const TURN_LEFT_KEYS: Shortcut = Shortcut::command('l');
/// ⌘L is also Open Location…, as in Safari, whenever no picture or film shows to be turned: a
/// web tab shows neither (ADR-0028).
pub const OPEN_LOCATION_KEYS: Shortcut = Shortcut::command('l');
/// ⌘F finds in a web page, as in Safari; a terminal's and a conversation's ⌘F are their own.
pub const FIND_IN_PAGE_KEYS: Shortcut = Shortcut::command('f');
/// ⌘+, ⌘- and ⌘0 draw a web page larger, smaller and at its own size, as in every browser, and the
/// app where no web page is in front. ⌘= is ⌘+ with no Shift.
pub const ZOOM_IN_KEYS: Shortcut = Shortcut::command('+');
const ZOOM_IN_PLAIN_KEYS: Shortcut = Shortcut::command('=');
pub const ZOOM_OUT_KEYS: Shortcut = Shortcut::command('-');
pub const ACTUAL_SIZE_KEYS: Shortcut = Shortcut::command('0');
pub const TURN_RIGHT_KEYS: Shortcut = Shortcut::with('l', COMMAND | OPTION);

/// The shortcut that jumps to the next session waiting for the person.
pub const NEXT_SESSION_KEYS: Shortcut = Shortcut::with('u', COMMAND | SHIFT);
/// The key that starts a terminal in the folder on screen.
pub const START_TERMINAL_KEYS: Shortcut = Shortcut::command('n');
/// The entry that starts a terminal, in the menu bar; the sessions list's first row runs it.
pub const START_TERMINAL_ENTRY: &str = "start-terminal";
/// ⌘⇧T: Reopen Closed Tab, as in every browser.
pub const REOPEN_CLOSED_TAB_KEYS: Shortcut = Shortcut::with('t', COMMAND | SHIFT);

/// ⌘K: Search, the command palette (`commands`), as Linear, Notion and Slack open theirs. Its
/// menu entry shows under View, and an empty tab names it, so the key can be found.
pub const SEARCH_KEYS: Shortcut = Shortcut::command('k');

/// The entry that opens the settings file at the keys of every command (`shortcuts`).
const SHORTCUTS_ENTRY: &str = "keyboard-shortcuts";
/// The entries of two of the platform's commands (`Entry::system_named`).
const FULL_SCREEN_ENTRY: &str = "full-screen";
const MINIMIZE_ENTRY: &str = "minimize";

/// Finder's shortcut for showing hidden files, also listed in the command palette.
pub const HIDDEN_FILES_KEYS: Shortcut = Shortcut::with('.', COMMAND | SHIFT);

/// The key of the words for the command that shows the open file another way: what it would
/// show, or hide when that is what shows now.
fn other_view_words(state: &BarState) -> Key {
    let shown = state.shown_as_text == Some(true);
    match (shown, state.text_is_details) {
        (true, true) => key::MENU_HIDE_DETAILS,
        (false, true) => key::MENU_SHOW_DETAILS,
        (true, false) => key::MENU_HIDE_SOURCE,
        (false, false) => key::MENU_SHOW_SOURCE,
    }
}

/// What hiding the sidebar, or showing it while it is `hidden`, is called: in the View menu and
/// on the title bar's button.
pub fn sidebar_words(hidden: bool) -> Key {
    if hidden {
        key::MENU_SHOW_SIDEBAR
    } else {
        key::MENU_HIDE_SIDEBAR
    }
}

/// What the app's own menu has on a Mac alone. Elsewhere no system does it, and its keys are free.
fn only_on_a_mac(state: &BarState) -> Vec<Entry> {
    if state.desktop != Desktop::Mac {
        return Vec::new();
    }
    let say = |key: Key| strings::text(state.language, key);
    vec![
        Entry::separator(),
        Entry {
            submenu: Some(Menu::new(say(key::MENU_SERVICES), Vec::new())),
            ..Entry::system(Role::Services, say(key::MENU_SERVICES))
        },
        Entry::separator(),
        Entry::system(Role::Hide, say(key::MENU_HIDE)).keys(Shortcut::command('h')),
        Entry::system(Role::HideOthers, say(key::MENU_HIDE_OTHERS))
            .keys(Shortcut::with('h', COMMAND | OPTION)),
        Entry::system(Role::ShowAll, say(key::MENU_SHOW_ALL)),
    ]
}

/// The menu bar. The sidebar item says what it does next, and is enabled while a folder shows.
/// The update item shows the update's status and is disabled while one is in progress.
pub fn menu_bar(state: BarState) -> Vec<Menu> {
    let say = |key: Key| strings::text(state.language, key);
    let sidebar = Entry::item("sidebar", say(sidebar_words(state.sidebar_hidden)))
        .keys(SIDEBAR_KEYS)
        .enabled(state.folder_shows);
    let speech = Menu::new(
        say(key::MENU_SPEECH),
        vec![
            Entry::system(Role::StartSpeaking, say(key::MENU_START_SPEAKING)),
            Entry::system(Role::StopSpeaking, say(key::MENU_STOP_SPEAKING)),
        ],
    );
    let window = Menu::new(
        say(key::MENU_WINDOW),
        vec![
            Entry::system_named(MINIMIZE_ENTRY, Role::Minimize, say(key::MENU_MINIMIZE))
                .keys(Shortcut::command('m')),
            Entry::system(Role::Zoom, say(key::MENU_ZOOM)),
            Entry::separator(),
            Entry::system(Role::BringAllToFront, say(key::MENU_BRING_ALL_TO_FRONT)),
        ],
    )
    .playing(MenuRole::Window);
    let help = Menu::new(
        say(key::MENU_HELP),
        vec![
            Entry::item("logs", say(key::MENU_OPEN_DIAGNOSTIC_LOGS)),
            Entry::item("acknowledgements", say(key::MENU_ACKNOWLEDGEMENTS)),
            Entry::separator(),
            Entry::item("help", say(key::MENU_NORTHROOM_HELP)),
        ],
    )
    .playing(MenuRole::Help);
    vec![
        Menu::new(
            "Northroom",
            vec![
                Entry::system(Role::About, say(key::MENU_ABOUT)),
                Entry::item("updates", state.update_label).enabled(state.update_enabled),
                Entry::separator(),
                Entry::item("settings", say(key::MENU_SETTINGS)).keys(Shortcut::command(',')),
                Entry::item(SHORTCUTS_ENTRY, say(key::MENU_KEYBOARD_SHORTCUTS)),
                Entry::item("change-drive", say(key::MENU_CHANGE_DRIVE_FOLDER))
                    .enabled(state.drive_changeable),
                // Stays when the rules forbid links, to say that they do (`closed_prompt`).
                Entry::item("connect-phone", say(key::MENU_CONNECT_PHONE)),
            ]
            .into_iter()
            .chain(
                state
                    .links
                    .then(|| Entry::item("connect-machine", say(key::MENU_CONNECT_MACHINE))),
            )
            .chain(
                state
                    .stays
                    .map(|stays| Entry::item(STAY, say(key::MENU_STAY_REACHABLE)).ticked(stays)),
            )
            .chain(forget_phone_entry(
                state.phones,
                say(key::MENU_FORGET_PHONE),
            ))
            .chain(only_on_a_mac(&state))
            .chain([
                Entry::separator(),
                Entry::item("quit", say(key::MENU_QUIT)).keys(Shortcut::command('q')),
            ])
            .collect(),
        )
        .playing(MenuRole::App),
        file_bar(&state),
        Menu::new(
            say(key::MENU_EDIT),
            vec![
                Entry::system(Role::Undo, say(key::MENU_UNDO)).keys(Shortcut::command('z')),
                Entry::system(Role::Redo, say(key::MENU_REDO))
                    .keys(Shortcut::with('z', COMMAND | SHIFT)),
                Entry::separator(),
                Entry::system(Role::Cut, say(key::MENU_CUT)).keys(Shortcut::command('x')),
                Entry::system(Role::Copy, say(key::MENU_COPY)).keys(Shortcut::command('c')),
                Entry::system(Role::Paste, say(key::MENU_PASTE)).keys(Shortcut::command('v')),
                Entry::system(
                    Role::PasteAndMatchStyle,
                    say(key::MENU_PASTE_AND_MATCH_STYLE),
                )
                .keys(Shortcut::with('v', COMMAND | OPTION | SHIFT)),
                Entry::system(Role::Delete, say(key::MENU_DELETE)),
                Entry::system(Role::SelectAll, say(key::MENU_SELECT_ALL))
                    .keys(Shortcut::command('a')),
            ]
            .into_iter()
            .chain(state.sends.entries(state.language))
            .chain([
                Entry::separator(),
                Entry::submenu(say(key::MENU_SPEECH), speech),
            ])
            .collect(),
        )
        .playing(MenuRole::Edit),
        Menu::new(
            say(key::MENU_VIEW),
            [
                Entry::item("palette", say(key::MENU_SEARCH)).keys(SEARCH_KEYS),
                web_entry(
                    Entry::item("open-location", say(key::MENU_OPEN_LOCATION))
                        .keys(OPEN_LOCATION_KEYS)
                        .enabled(state.locates && !state.turns),
                ),
                Entry::separator(),
                sidebar,
            ]
            .into_iter()
            .chain(
                state
                    .open_widget
                    .filter(|_| state.folder_shows)
                    .map(|action| widget_entry(action, state.language)),
            )
            .chain([
                widgets_entry(&state),
                edit_widgets_entry(&state),
                Entry::separator(),
                Entry::item("reload", say(key::MENU_RELOAD)).keys(Shortcut::command('r')),
                web_entry(
                    Entry::item("open-in-browser", say(key::MENU_OPEN_IN_BROWSER))
                        .enabled(state.web == Some(true)),
                ),
                Entry::item("source", say(other_view_words(&state)))
                    .keys(SOURCE_KEYS)
                    .enabled(state.shown_as_text.is_some()),
                Entry::item("turn-left", say(key::MENU_TURN_LEFT))
                    .keys(TURN_LEFT_KEYS)
                    .enabled(state.turns),
                Entry::item("turn-right", say(key::MENU_TURN_RIGHT))
                    .keys(TURN_RIGHT_KEYS)
                    .enabled(state.turns),
                Entry::separator(),
                Entry::item("zoom-in", say(key::MENU_ZOOM_IN)).keys(ZOOM_IN_KEYS),
                Entry::item("zoom-out", say(key::MENU_ZOOM_OUT)).keys(ZOOM_OUT_KEYS),
                Entry::item("actual-size", say(key::MENU_ACTUAL_SIZE)).keys(ACTUAL_SIZE_KEYS),
                Entry::separator(),
                Entry::system_named(
                    FULL_SCREEN_ENTRY,
                    Role::FullScreen,
                    say(key::MENU_TOGGLE_FULL_SCREEN),
                )
                .keys(Shortcut::with('f', COMMAND | CONTROL)),
                Entry::item("hidden-files", say(key::MENU_HIDDEN_FILES))
                    .keys(HIDDEN_FILES_KEYS)
                    .hidden(),
                Entry::item("home", say(key::MENU_HOME))
                    .keys(Shortcut::command('t'))
                    .hidden(),
                Entry::item("close-tab", say(key::MENU_CLOSE_TAB))
                    .keys(Shortcut::command('w'))
                    .hidden(),
                Entry::item("reopen-closed-tab", say(key::MENU_REOPEN_CLOSED_TAB))
                    .keys(REOPEN_CLOSED_TAB_KEYS)
                    .hidden(),
                Entry::item("back", say(key::MENU_BACK))
                    .keys(Shortcut::command('['))
                    .hidden(),
                Entry::item("forward", say(key::MENU_FORWARD))
                    .keys(Shortcut::command(']'))
                    .hidden(),
                Entry::item("next-session", say(key::MENU_NEXT_SESSION))
                    .keys(NEXT_SESSION_KEYS)
                    .hidden(),
                Entry::item("find-in-page", say(key::MENU_FIND_IN_PAGE))
                    .keys(FIND_IN_PAGE_KEYS)
                    .enabled(state.web.is_some())
                    .hidden(),
                Entry::item("zoom-in-plain", say(key::MENU_ZOOM_IN))
                    .keys(ZOOM_IN_PLAIN_KEYS)
                    .hidden(),
            ])
            .chain(computers::keys())
            .collect(),
        ),
        window,
        help,
    ]
}

/// What starts the id of a File menu item that is one of the tree's commands: the folder menu
/// entry it runs on the tree's selected files follows (`folder_command`).
pub const FILE_ENTRY: &str = "file:";

/// The menu bar's File menu: what a right click in the tree offers, for the person who has not
/// found that the tree takes one. A context menu is out of sight until it is asked for, so its
/// commands are in the menu bar too, where a person who is lost looks and where Help finds
/// them by name. Its items act on the tree's selected files, and are off while the tree is out
/// of sight or has nothing of theirs selected, as the Finder's are: Open in New Tab, Rename
/// and Change Icon take one file, the rest any number. A new page or folder is made, and files
/// are imported, in the folder a new session starts in. New session is the item ⌘N runs. It
/// shows no other key: a key listed here would act on the tree from any view that passed it
/// on. Open, Copy, Paste and a widget's and a session's commands are left out, which a press
/// on the row, the Edit and View menus and the sessions list have.
fn file_bar(state: &BarState) -> Menu {
    let say = |key: Key| strings::text(state.language, key);
    let tree = state.folder_shows && !state.sidebar_hidden;
    let files = state.files;
    let (any, one) = (tree && files.count > 0, tree && files.count == 1);
    let item = |id: &str, words: Key, on: bool| filed(Entry::item(id, say(words)).enabled(on));
    let icon = match files.icons.filter(|_| one) {
        Some(choice) => filed(icons::entry(choice, state.language)),
        None => item("icon", key::ICON_CHANGE, false),
    };
    let mut entries = vec![
        item("new-page", key::MENU_NEW_PAGE, tree),
        item("new-folder", key::MENU_NEW_FOLDER, tree),
        Entry::item(START_TERMINAL_ENTRY, say(key::MENU_NEW_TERMINAL)).keys(START_TERMINAL_KEYS),
        item("import", key::MENU_IMPORT, tree),
        Entry::separator(),
        item(
            "open-new-tab",
            key::MENU_OPEN_IN_NEW_TAB,
            one && !files.folder,
        ),
        Entry::separator(),
        item("rename", key::MENU_RENAME, one),
        icon,
        item("compress", key::MENU_COMPRESS, any),
        item("duplicate", key::MENU_DUPLICATE, any),
        Entry::separator(),
    ];
    if state.desktop.shares() {
        entries.push(item("share", key::MENU_SHARE, any));
    }
    entries.extend([
        item("reveal", state.desktop.reveal_words(), any),
        Entry::separator(),
        item("trash", key::MENU_MOVE_TO_TRASH, any),
    ]);
    Menu::new(say(key::MENU_FILE), entries)
}

/// `entry` as the File menu lists it: its id, and the ids of its submenu's entries, after
/// `FILE_ENTRY`.
fn filed(mut entry: Entry) -> Entry {
    if !entry.id.is_empty() {
        entry.id = format!("{FILE_ENTRY}{}", entry.id);
    }
    if let Some(menu) = &mut entry.submenu {
        menu.entries = std::mem::take(&mut menu.entries)
            .into_iter()
            .map(filed)
            .collect();
    }
    entry
}

/// `entry`, an item of web tabs (ADR-0028), hidden where there are none (`web::TABS`).
fn web_entry(entry: Entry) -> Entry {
    if crate::web::TABS {
        entry
    } else {
        entry.enabled(false).hidden()
    }
}

/// The menu of the menu bar's Northroom icon: each session in `running` waiting for the person
/// (`sessions::waiting`), by name and request, which opens it; then Open Northroom, the update
/// item as in the menu bar, and Quit Northroom.
pub fn tray(
    update_label: &str,
    update_enabled: bool,
    running: &[crate::sessions::Running],
    language: &str,
) -> Menu {
    let say = |key: Key| strings::text(language, key);
    let mut entries: Vec<Entry> = crate::sessions::waiting(running)
        .into_iter()
        .map(|session| {
            Entry::item(
                session_entry_of(&session.id),
                format!("{} · {}", session.name, session.activity.label(language)),
            )
        })
        .collect();
    if !entries.is_empty() {
        entries.push(Entry::separator());
    }
    entries.extend([
        Entry::item("open", say(key::MENU_OPEN_NORTHROOM)),
        Entry::separator(),
        Entry::item("updates", update_label).enabled(update_enabled),
        Entry::item("quit", say(key::MENU_QUIT)).keys(Shortcut::command('q')),
    ]);
    Menu::new("", entries)
}

/// The tooltip on the menu bar's Northroom icon.
pub const TRAY_TOOLTIP: &str = "Northroom";

/// The id of the item that keeps this computer reachable while the app is closed.
const STAY: &str = "stay-reachable";

/// The item that forgets a paired phone or computer: a menu of them by name, each with when it was
/// last connected, so one the person does not know stands out. No item when none is paired.
fn forget_phone_entry(phones: &[crate::remote::app::Paired], title: &str) -> Option<Entry> {
    if phones.is_empty() {
        return None;
    }
    let entries = phones
        .iter()
        .map(|phone| {
            let key = crate::remote::devices::key_hex(&phone.key);
            let title = match last_connected(phone) {
                Some(when) => format!("{} ({when})", phone.name),
                None => phone.name.clone(),
            };
            Entry::item(format!("{FORGET_PHONE_ID}{key}"), title)
        })
        .collect();
    Some(Entry::submenu(title, Menu::new(title, entries)))
}

/// When `phone` was last connected, in words; `None` when that is not known.
fn last_connected(phone: &crate::remote::app::Paired) -> Option<String> {
    if phone.connected {
        let language = crate::ffi::interface_language();
        return Some(strings::text(language, key::DEVICE_CONNECTED).to_owned());
    }
    let seen = std::time::UNIX_EPOCH + std::time::Duration::from_secs(phone.seen?);
    let since = seen.elapsed().unwrap_or_default().as_secs();
    Some(crate::sessions::conversation::commands::minutes_ago(
        since / 60,
    ))
}

/// The action for a menu bar or tray item id.
pub fn bar_command(id: &str) -> Option<BarCommand> {
    if let Some(send) = text::Send::of(id) {
        return Some(BarCommand::Send(send));
    }
    if let Some(entry) = id.strip_prefix(FILE_ENTRY) {
        return folder_command(entry).map(BarCommand::File);
    }
    if let Some(key) = id.strip_prefix(FORGET_PHONE_ID) {
        return crate::remote::devices::parse_key_hex(key).map(BarCommand::ForgetPhone);
    }
    Some(match id {
        "updates" => BarCommand::CheckForUpdates,
        "settings" => BarCommand::ShowSettings,
        SHORTCUTS_ENTRY => BarCommand::EditShortcuts,
        "change-drive" => BarCommand::ChooseDrive,
        "connect-phone" => BarCommand::ConnectPhone,
        "connect-machine" => BarCommand::ConnectMachine,
        STAY => BarCommand::ToggleStay,
        "sidebar" => BarCommand::ToggleSidebar,
        "widgets" => BarCommand::ToggleWidgets,
        "edit-widgets" => BarCommand::EditWidgets,
        PIN_WIDGET => BarCommand::Widget(WidgetAction::Pin),
        REMOVE_WIDGET => BarCommand::Widget(WidgetAction::Remove),
        "reload" => BarCommand::Reload,
        "source" => BarCommand::ToggleSource,
        "turn-left" => BarCommand::Turn { clockwise: false },
        "turn-right" => BarCommand::Turn { clockwise: true },
        "hidden-files" => BarCommand::ToggleHiddenFiles,
        "palette" => BarCommand::TogglePalette,
        "home" => BarCommand::Home,
        START_TERMINAL_ENTRY => BarCommand::StartTerminal,
        "close-tab" => BarCommand::CloseTab,
        "quit" => BarCommand::Quit,
        "reopen-closed-tab" => BarCommand::ReopenClosedTab,
        "back" => BarCommand::Back,
        "forward" => BarCommand::Forward,
        "logs" => BarCommand::OpenDiagnosticLogs,
        "acknowledgements" => BarCommand::OpenAcknowledgements,
        "help" => BarCommand::OpenHelp,
        "open" => BarCommand::ShowWindow,
        "next-session" => BarCommand::ShowNextSession,
        "open-location" => BarCommand::OpenLocation,
        "find-in-page" => BarCommand::FindInPage,
        "zoom-in" | "zoom-in-plain" => BarCommand::Zoom(Step::Closer),
        "zoom-out" => BarCommand::Zoom(Step::Farther),
        "actual-size" => BarCommand::Zoom(Step::Actual),
        "open-in-browser" => BarCommand::OpenInBrowser,
        _ => return None,
    })
}

/// The action of a palette command (`commands::drive_commands`), the same as its menu item's.
pub fn palette_command(id: &str) -> Option<BarCommand> {
    match id {
        "drive.toggle-hidden-files" => Some(BarCommand::ToggleHiddenFiles),
        "drive.change-folder" => Some(BarCommand::ChooseDrive),
        "drive.start-terminal" => Some(BarCommand::StartTerminal),
        _ => None,
    }
}

// MARK: A folder's menus

/// The desktop platform, for folder menu entries that differ by platform: the file manager's
/// name, and Linux has no share sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Mac,
    Windows,
    Linux,
}

impl Desktop {
    /// The desktop this app is built for.
    pub const fn this() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Whether it has a file share sheet: macOS and Windows do, Linux does not.
    fn shares(self) -> bool {
        match self {
            Self::Mac | Self::Windows => true,
            Self::Linux => false,
        }
    }

    /// "Show in Finder", "Show in File Explorer", or on Linux "Show in Folder".
    fn reveal_words(self) -> Key {
        match self {
            Self::Mac => key::MENU_SHOW_IN_FINDER,
            Self::Windows => key::MENU_SHOW_IN_FILE_EXPLORER,
            Self::Linux => key::MENU_SHOW_IN_FOLDER,
        }
    }
}

/// The clipboard contents, as a folder's Paste sees them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clipboard {
    Files,
    Other,
}

/// Whether a file's folder accepts new files beside it, as Compress creates. A system-protected
/// folder does not, just as it takes no import or paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    TakesFiles,
    Protected,
}

/// One of the files a folder's menu is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub widget: Option<WidgetAction>,
    pub icons: Option<crate::settings::icons::Choice>,
    pub id: String,
    pub title: String,
    /// Why the system protects it from changes, as shown text; `None` for an ordinary file.
    pub protection: Option<&'static str>,
    /// Whether its folder accepts new files. A menu's archive goes beside its first file.
    pub beside: Beside,
    /// A terminal file; several opened together share one tab, side by side.
    pub terminal: bool,
    /// A terminal file with a running session, which its menu can end.
    pub running: bool,
    /// A folder that accepts new files, which its menu can start a terminal in.
    pub folder: bool,
}

fn trash_entry(enabled: bool, language: &str) -> Entry {
    Entry::item("trash", strings::text(language, key::MENU_MOVE_TO_TRASH))
        .icon(Glyph::Trash)
        .enabled(enabled)
        .destructive()
}

/// The menu for a row of the tree, about `group` (the rows from `menu_group`). It follows
/// Finder's grouping and order: Open, Open in New Tab, Move to Trash, Rename (for one file),
/// Compress and Duplicate, Copy, Share… and Show in Finder, then why the first protected file
/// is protected. Like Finder's, it names neither the file nor the count and shows no shortcuts.
/// A protected file cannot be renamed or trashed; read-only
/// actions stay enabled. Compress writes its archive beside the first file, so it is enabled
/// only where that folder accepts new files.
pub fn file_menu(group: &[File], desktop: Desktop, language: &str) -> Menu {
    let say = |key: Key| strings::text(language, key);
    let protection = group.iter().find_map(|file| file.protection);
    let free = protection.is_none();
    let one = match group {
        [file] => Some(file),
        _ => None,
    };
    let opening = opening_entries(group, language);
    let mut changing = Vec::new();
    if one.is_some() {
        changing.push(
            Entry::item("rename", say(key::MENU_RENAME))
                .icon(Glyph::PencilSimple)
                .enabled(free),
        );
    }
    if let Some(choices) = one.and_then(|file| file.icons.as_ref()) {
        changing.push(icons::entry(choices, language));
    }
    let beside = group.first().map(|file| file.beside);
    changing.extend([
        Entry::item("compress", say(key::MENU_COMPRESS))
            .icon(Glyph::FileZip)
            .enabled(beside == Some(Beside::TakesFiles)),
        Entry::item("duplicate", say(key::MENU_DUPLICATE)).icon(Glyph::CopyPlus),
    ]);
    let mut sending = sending_entries(desktop, language);
    sending.push(reveal_entry(desktop, language));
    let labelling: Vec<Entry> = protection.map(Entry::label).into_iter().collect();
    let groups = [
        opening,
        vec![trash_entry(free, language)],
        changing,
        sending,
        labelling,
    ];
    let mut entries: Vec<Entry> = Vec::new();
    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !entries.is_empty() {
            entries.push(Entry::separator());
        }
        entries.extend(group);
    }
    Menu::new("", entries).wide(192.0)
}

/// Copy, and Share… where the system has a share sheet: what sends a file to someone, in the
/// tree's menu and a tab's.
fn sending_entries(desktop: Desktop, language: &str) -> Vec<Entry> {
    let mut entries =
        vec![Entry::item("copy", strings::text(language, key::MENU_COPY)).icon(Glyph::Copy)];
    if desktop.shares() {
        entries.push(
            Entry::item("share", strings::text(language, key::MENU_SHARE)).icon(Glyph::Export),
        );
    }
    entries
}

fn reveal_entry(desktop: Desktop, language: &str) -> Entry {
    Entry::item("reveal", strings::text(language, desktop.reveal_words()))
        .icon(Glyph::ArrowSquareOut)
}

/// Open for one file, with Open in New Tab for a file a tab can show, End Session for a
/// running terminal, and New terminal for a folder, which starts one inside it; Open alone
/// for terminals selected together.
fn opening_entries(group: &[File], language: &str) -> Vec<Entry> {
    let say = |key: Key| strings::text(language, key);
    let open = || Entry::item("open", say(key::MENU_OPEN)).icon(Glyph::FolderOpen);
    let [file] = group else {
        let together = group.len() > 1 && group.iter().all(|file| file.terminal);
        return if together { vec![open()] } else { Vec::new() };
    };
    let mut opening = vec![open()];
    if !file.folder {
        opening.push(Entry::item("open-new-tab", say(key::MENU_OPEN_IN_NEW_TAB)).icon(Glyph::Plus));
    }
    if let Some(action) = file.widget {
        opening.push(widget_entry(action, language));
    }
    if file.running {
        opening.push(Entry::item("end-session", say(key::MENU_END_SESSION)).icon(Glyph::Close));
    }
    if file.folder {
        opening.push(
            Entry::item("new-terminal-inside", say(key::MENU_NEW_TERMINAL))
                .icon(Glyph::TerminalPlus),
        );
    }
    opening
}

/// The files a row's menu is about: the selected group when the clicked row is part of it,
/// else the clicked row alone.
pub fn menu_group<'a>(clicked: &'a str, selected: &'a [String]) -> Vec<&'a str> {
    if selected.len() > 1 && selected.iter().any(|id| id == clicked) {
        selected.iter().map(String::as_str).collect()
    } else {
        vec![clicked]
    }
}

/// The menu for the tree's empty space, 176 pt wide: what can be created in the folder, import
/// and paste. Paste is enabled while the clipboard holds files. In a system-protected folder
/// (`refusal`) the new terminal, import and paste entries are omitted, and New page and New
/// folder are disabled.
pub fn background_menu(refusal: Option<&str>, clipboard: Clipboard, language: &str) -> Menu {
    let say = |key: Key| strings::text(language, key);
    let open = refusal.is_none();
    let mut entries = Vec::new();
    entries.push(
        Entry::item("new-page", say(key::MENU_NEW_PAGE))
            .icon(Glyph::FilePlus)
            .enabled(open),
    );
    entries.push(
        Entry::item("new-folder", say(key::MENU_NEW_FOLDER))
            .icon(Glyph::FolderPlus)
            .enabled(open),
    );
    if open {
        entries.extend([
            Entry::item("new-terminal", say(key::MENU_NEW_TERMINAL)).icon(Glyph::TerminalPlus),
            Entry::separator(),
            Entry::item("import", say(key::MENU_IMPORT)).icon(Glyph::Import),
            Entry::item("paste", say(key::MENU_PASTE))
                .icon(Glyph::ClipboardPaste)
                .enabled(clipboard == Clipboard::Files),
        ]);
    }
    Menu::new("", entries).wide(176.0)
}

/// The action of a folder menu entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderCommand {
    Widget(WidgetAction),
    Icon(crate::settings::icons::Change),
    Open,
    /// Opens the file in a new tab beside the active one.
    OpenInNewTab,
    /// Ends the terminal file's session, keeping the file.
    EndSession,
    Rename,
    /// Copies each file beside itself with a number.
    Duplicate,
    /// Writes the files into one zip archive beside the first.
    Compress,
    /// Copies the files to the clipboard.
    Copy,
    /// Opens the share sheet for the files.
    Share,
    /// Shows the files in the system file manager.
    Reveal,
    Trash,
    NewPage,
    NewFolder,
    NewTerminal,
    /// A terminal inside the clicked folder (`Columns::create_terminal_inside`).
    NewTerminalInside,
    Import,
    /// Copies the clipboard's files into the folder.
    Paste,
}

/// The action for folder menu entry `id`.
pub fn folder_command(id: &str) -> Option<FolderCommand> {
    Some(match id {
        "open" => FolderCommand::Open,
        "open-new-tab" => FolderCommand::OpenInNewTab,
        PIN_WIDGET => FolderCommand::Widget(WidgetAction::Pin),
        REMOVE_WIDGET => FolderCommand::Widget(WidgetAction::Remove),
        "end-session" => FolderCommand::EndSession,
        "rename" => FolderCommand::Rename,
        "duplicate" => FolderCommand::Duplicate,
        "compress" => FolderCommand::Compress,
        "copy" => FolderCommand::Copy,
        "share" => FolderCommand::Share,
        "reveal" => FolderCommand::Reveal,
        "trash" => FolderCommand::Trash,
        "new-page" => FolderCommand::NewPage,
        "new-folder" => FolderCommand::NewFolder,
        "new-terminal" => FolderCommand::NewTerminal,
        "new-terminal-inside" => FolderCommand::NewTerminalInside,
        "import" => FolderCommand::Import,
        "paste" => FolderCommand::Paste,
        _ => FolderCommand::Icon(icons::command(id)?),
    })
}

// MARK: Dialogs a menu opens

/// A dialog's two buttons: the one that does what it asks, and the one that does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buttons {
    pub action: &'static str,
    pub cancel: &'static str,
}

/// A dialog: its title, the sentence under it, the field and its initial value, and its two
/// buttons. One that shows a code (`pair_prompt`) is drawn as the code alone; its title only
/// names it.
/// A `destructive` one has its action in the warning colour and no close mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub title: String,
    pub message: Option<String>,
    pub value: Option<String>,
    pub buttons: Option<Buttons>,
    pub destructive: bool,
    /// The field holds a password: shown as bullets, never trimmed.
    pub secret: bool,
    /// A QR code (`remote::code::modules`), drawn in place of everything else.
    pub code: Option<Vec<Vec<bool>>>,
}

/// The words for `key` in `language`.
pub fn say(language: &str, key: Key) -> &'static str {
    strings::text(language, key)
}

/// The notice's title when the phone link could not start, in `language`.
pub fn pair_failed(language: &str) -> &'static str {
    strings::text(language, key::DIALOG_PAIR_FAILED)
}

/// The dialog that shows a phone the pairing link as the QR code `code`, alone on the window but
/// for the two buttons under it: a computer has no camera, so the link is copied on one and pasted
/// on the other.
/// It closes by Escape or a press outside it, and by itself once a phone pairs or the code
/// goes stale.
pub fn pair_prompt(code: Vec<Vec<bool>>, language: &str) -> Prompt {
    Prompt {
        title: strings::text(language, key::DIALOG_PAIR_TITLE).to_owned(),
        message: None,
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_PAIR_PASTE),
            cancel: strings::text(language, key::DIALOG_PAIR_COPY),
        }),
        destructive: false,
        secret: false,
        code: Some(code),
    }
}

/// What takes the place of the dialogs that link this computer with another when its rules forbid
/// that: who turned it off, or what is wrong with the rules. It asks nothing.
pub fn closed_prompt(closed: &northroom_link::rules::Closed, language: &str) -> Prompt {
    let (title, message) = crate::rules::words(closed, language);
    Prompt {
        title: title.to_owned(),
        message: Some(message),
        value: None,
        buttons: None,
        destructive: false,
        secret: false,
        code: None,
    }
}

/// The question before this computer is paired with the one called `name`, whose link was pasted:
/// anyone can send a link, and each of the two then reaches all the person's devices.
pub fn join_prompt(name: &str, language: &str) -> Prompt {
    Prompt {
        title: strings::format(language, key::DIALOG_JOIN_TITLE, &[("name", name)]),
        message: Some(strings::text(language, key::DIALOG_JOIN_MESSAGE).to_owned()),
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_MACHINE_ACTION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: false,
        secret: false,
        code: None,
    }
}

/// What is paired with this computer and about to be forgotten.
#[derive(Clone, Copy)]
pub enum Forgotten {
    /// A phone or a computer that connects to this one.
    Device,
    /// A computer whose drive is shown here: what never got there goes with it.
    ComputerShownHere,
}

/// The confirmation before forgetting `what`, which is called `name`.
pub fn forget_phone_prompt(name: &str, what: Forgotten, language: &str) -> Prompt {
    let message = match what {
        Forgotten::Device => key::DIALOG_FORGET_PHONE_MESSAGE,
        Forgotten::ComputerShownHere => key::DIALOG_FORGET_COMPUTER_MESSAGE,
    };
    Prompt {
        title: strings::text(language, key::DIALOG_FORGET_PHONE_TITLE).replace("{name}", name),
        message: Some(strings::text(language, message).to_owned()),
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_FORGET_PHONE_ACTION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: true,
        secret: false,
        code: None,
    }
}

/// The open panel's button that copies files into the folder, in `language`.
pub fn import_button(language: &str) -> &'static str {
    strings::text(language, key::DIALOG_IMPORT)
}

fn naming(title: &str, value: &str, language: &str) -> Prompt {
    Prompt {
        title: title.to_owned(),
        message: None,
        value: Some(value.to_owned()),
        buttons: Some(Buttons {
            action: strings::text(language, key::COMMON_SAVE),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: false,
        secret: false,
        code: None,
    }
}

/// The dialog that asks for a locked file's password, saying so when `wrong`, the last one
/// typed, didn't open it.
pub fn unlock_prompt(name: &str, wrong: bool, language: &str) -> Prompt {
    let message = if wrong {
        key::DIALOG_UNLOCK_WRONG
    } else {
        key::DIALOG_UNLOCK_MESSAGE
    };
    Prompt {
        title: strings::text(language, key::DIALOG_UNLOCK_TITLE).replace("{name}", name),
        message: Some(strings::text(language, message).to_owned()),
        value: Some(String::new()),
        buttons: Some(Buttons {
            action: strings::text(language, key::MENU_OPEN),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: false,
        secret: true,
        code: None,
    }
}

/// The rename dialog, with the file's current name to type over.
pub fn rename_prompt(title: &str, language: &str) -> Prompt {
    naming(strings::text(language, key::MENU_RENAME), title, language)
}

/// A name from a dialog field, trimmed of surrounding whitespace; `None` when that leaves
/// nothing, since a name is required.
pub fn name_of(typed: &str) -> Option<String> {
    let name = typed.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

// MARK: Notices

/// The notice when the drive refused a change; the refusal's text goes under it.
pub fn update_failed(language: &str) -> &'static str {
    strings::text(language, key::DIALOG_UPDATE_FAILED)
}

/// The notice when files dropped on a terminal could not be passed to its program.
pub fn add_failed(language: &str) -> &'static str {
    strings::text(language, key::DIALOG_ADD_FAILED)
}

pub fn add_failed_detail(terminal: &str, language: &str) -> String {
    strings::format(
        language,
        key::DIALOG_ADD_FAILED_DETAIL,
        &[("terminal", terminal)],
    )
}

// MARK: The page's menus

/// The menu for a page block of `kind`, opened from its ⋮⋮ handle: duplicate, delete, and for a
/// text block the kinds it can become (dividers and tables are inserted, not converted to). It is
/// 224 pt wide, with glyphs 8 pt from their labels, a small muted "Turn into" heading and
/// monospace shortcuts.
pub fn page_block_menu(kind: &crate::page::BlockKind, language: &str) -> Menu {
    use crate::page::edit::{Kind, COMMANDS};
    use crate::page::BlockKind;
    let say = |key: Key| strings::text(language, key);
    let mut entries = vec![
        Entry::item("duplicate", say(key::MENU_DUPLICATE))
            .icon(Glyph::CopyPlus)
            .keys(Shortcut::command('d')),
        Entry::item("delete", say(key::MENU_DELETE))
            .icon(Glyph::Trash)
            .keys(Shortcut::with(DELETE_KEY, 0)),
    ];
    let words = !matches!(
        kind,
        BlockKind::Divider
            | BlockKind::Table { .. }
            | BlockKind::Media { .. }
            | BlockKind::Player { .. }
    );
    if words {
        entries.push(Entry::label(say(key::MENU_TURN_INTO)));
        for (index, command) in COMMANDS.iter().enumerate() {
            if !matches!(command.kind, Kind::Divider | Kind::Table) {
                entries.push(
                    Entry::item(format!("turn:{index}"), say(command.label)).icon(command.icon),
                );
            }
        }
    }
    Menu {
        icon_gap: 8.0,
        quiet_labels: true,
        ..Menu::new("", entries).wide(224.0)
    }
}

/// The action of a block menu entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageBlockCommand {
    Duplicate,
    Delete,
    /// Converts the block to `/` menu entry `n` (`page::edit::COMMANDS`).
    Turn(usize),
}

pub fn page_block_command(id: &str) -> Option<PageBlockCommand> {
    if let Some(index) = id.strip_prefix("turn:") {
        return index
            .parse()
            .ok()
            .filter(|&index| index < crate::page::edit::COMMANDS.len())
            .map(PageBlockCommand::Turn);
    }
    Some(match id {
        "duplicate" => PageBlockCommand::Duplicate,
        "delete" => PageBlockCommand::Delete,
        _ => return None,
    })
}

// MARK: The sessions' entries

/// The id prefix of the entry that shows a session, before its terminal file's id: what a
/// notice of it and its row in the menu bar icon's menu run.
const SESSION_ENTRY: &str = "session:";
const END_SESSION_ENTRY: &str = "end-session:";

/// The id of the entry that shows terminal file `file`'s session.
pub fn session_entry_of(file: &str) -> String {
    format!("{SESSION_ENTRY}{file}")
}

/// The id prefix of a row of the new-session menu, before the row's place in it.
const START_ENTRY: &str = "start:";
/// The id prefix of a row's X in that menu, which takes the row off it.
const REMOVE_START_ENTRY: &str = "remove-start:";
/// The id of that menu's Add Agent entry.
pub const ADD_AGENT_ENTRY: &str = "add-agent";

/// Whose list of what a session can start with the new-session menu shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StartList {
    ThisComputers,
    /// It is that computer's to change: its settings file holds it.
    AnotherComputers,
}

/// The new-session menu, of the sessions list's first row: what a session can start with
/// (`sessions::start::choices`), each by its command as typed, the one a plain press starts ticked
/// (`default`), then the plain terminal and Add Agent after a line. Each agent's row has an X
/// that takes it off the menu. Another computer's `list` has neither.
pub fn start_menu(
    choices: &[crate::sessions::start::Choice],
    default: Option<usize>,
    list: StartList,
    language: &str,
) -> Menu {
    use crate::sessions::start::Source;
    let changes = list == StartList::ThisComputers;
    let mut entries = Vec::new();
    for (at, choice) in choices.iter().enumerate() {
        if choice.source == Source::Terminal && !entries.is_empty() {
            entries.push(Entry::separator());
        }
        let row = Entry::item(format!("{START_ENTRY}{at}"), choice.name.clone())
            .ticked(default == Some(at));
        entries.push(if choice.source == Source::Terminal || !changes {
            row
        } else {
            row.ending(format!("{REMOVE_START_ENTRY}{at}"))
        });
    }
    if changes {
        entries.push(Entry::item(
            ADD_AGENT_ENTRY,
            strings::text(language, key::MENU_ADD_AGENT),
        ));
    }
    Menu::new("", entries).wide(200.0)
}

/// The place in the new-session menu of the row with entry `id`.
pub fn start_entry(id: &str) -> Option<usize> {
    id.strip_prefix(START_ENTRY)?.parse().ok()
}

/// The place in the new-session menu of the row whose X is entry `id`.
pub fn remove_start_entry(id: &str) -> Option<usize> {
    id.strip_prefix(REMOVE_START_ENTRY)?.parse().ok()
}

/// The dialog that asks for the command a new row of the new-session menu runs.
pub fn add_agent_prompt(language: &str) -> Prompt {
    Prompt {
        message: Some(strings::text(language, key::DIALOG_ADD_AGENT_MESSAGE).to_owned()),
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_ADD_AGENT_ACTION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        ..naming(
            strings::text(language, key::DIALOG_ADD_AGENT_TITLE),
            "",
            language,
        )
    }
}

/// The dialog that asks which machine to reach through SSH: what `ssh` is given for it.
pub fn connect_machine_prompt(language: &str) -> Prompt {
    Prompt {
        message: Some(strings::text(language, key::DIALOG_MACHINE_MESSAGE).to_owned()),
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_MACHINE_ACTION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        ..naming(
            strings::text(language, key::DIALOG_MACHINE_TITLE),
            "",
            language,
        )
    }
}

/// The question before a command from the settings file runs for the first time
/// (`sessions::start::Approved`): it names the program and shows the command whole.
pub fn start_command_prompt(name: &str, command: &str, language: &str) -> Prompt {
    Prompt {
        title: strings::text(language, key::DIALOG_START_COMMAND_TITLE).replace("{name}", name),
        message: Some(
            strings::text(language, key::DIALOG_START_COMMAND_MESSAGE)
                .replace("{command}", command),
        ),
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_START_COMMAND_ACTION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: false,
        secret: false,
        code: None,
    }
}

/// The id of a session row's X, which ends terminal file `file`'s session.
pub fn end_session_entry_of(file: &str) -> String {
    format!("{END_SESSION_ENTRY}{file}")
}

/// The terminal file whose session X entry `id` ends.
pub fn end_session_entry(id: &str) -> Option<&str> {
    id.strip_prefix(END_SESSION_ENTRY)
}

/// The confirmation before quitting while `count` sessions are working or waiting, since
/// quitting ends them. `None` for zero, and the app quits at once.
pub fn quit_prompt(count: usize, language: &str) -> Option<Prompt> {
    let message = match count {
        0 => return None,
        1 => strings::text(language, key::DIALOG_QUIT_ONE).to_owned(),
        _ => strings::text(language, key::DIALOG_QUIT_MANY).replace("{count}", &count.to_string()),
    };
    Some(Prompt {
        title: strings::text(language, key::DIALOG_QUIT_TITLE).to_owned(),
        message: Some(message),
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::MENU_QUIT),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: true,
        secret: false,
        code: None,
    })
}

/// The confirmation before ending `name`'s session doing `activity`: a warning while it is
/// working or waiting, like quitting a busy terminal. `None` when nothing would be lost, and it
/// ends at once.
pub fn end_session_prompt(
    name: &str,
    activity: crate::terminal::activity::Activity,
    language: &str,
) -> Option<Prompt> {
    use crate::terminal::activity::Activity;
    let message = match activity {
        Activity::Working => key::DIALOG_END_SESSION_WORKING,
        Activity::NeedsYou => key::DIALOG_END_SESSION_WAITING,
        _ => return None,
    };
    Some(Prompt {
        title: strings::text(language, key::DIALOG_END_SESSION_TITLE).replace("{name}", name),
        message: Some(strings::text(language, message).to_owned()),
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::MENU_END_SESSION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: true,
        secret: false,
        code: None,
    })
}

/// The terminal file for sessions menu entry `id`.
pub fn session_entry(id: &str) -> Option<&str> {
    id.strip_prefix(SESSION_ENTRY)
}

// MARK: A sessions list row's menu

/// The id prefix of the Open in New Tab entry of a sessions list row's menu, before the
/// terminal file's id.
const SESSION_TAB_ENTRY: &str = "session-tab:";

/// The right click menu of a running session's row in the sessions list, for terminal
/// file `id`: Open in New Tab, then End Session, which asks first as the row's X does.
pub fn listed_session_menu(id: &str, language: &str) -> Menu {
    let say = |key: Key| strings::text(language, key);
    Menu::new(
        "",
        vec![
            Entry::item(
                format!("{SESSION_TAB_ENTRY}{id}"),
                say(key::MENU_OPEN_IN_NEW_TAB),
            )
            .icon(Glyph::Plus),
            Entry::item(end_session_entry_of(id), say(key::MENU_END_SESSION)).icon(Glyph::Close),
        ],
    )
    .wide(192.0)
}

/// The terminal file whose session the Open in New Tab entry `id` shows in a tab of its own.
pub fn session_tab_entry(id: &str) -> Option<&str> {
    id.strip_prefix(SESSION_TAB_ENTRY)
}

/// The id prefix of the entry that ends several sessions, before their terminal files' ids
/// joined by commas, which an id never holds (`sessions::open`).
const END_SESSIONS_ENTRY: &str = "end-sessions:";

/// The right click menu of the rows `ids` selected together in the sessions list: one
/// row's menu (`listed_session_menu`) for one, else End N Sessions, which asks once first while
/// any of them is working or waiting.
pub fn listed_sessions_menu(ids: &[String], language: &str) -> Menu {
    let [one] = ids else {
        let words = strings::format(
            language,
            key::MENU_END_SESSIONS,
            &[("count", &ids.len().to_string())],
        );
        return Menu::new(
            "",
            vec![
                Entry::item(format!("{END_SESSIONS_ENTRY}{}", ids.join(",")), words)
                    .icon(Glyph::Close),
            ],
        )
        .wide(192.0);
    };
    listed_session_menu(one, language)
}

/// The terminal files whose sessions the End N Sessions entry `id` ends.
pub fn end_sessions_entry(id: &str) -> Option<Vec<&str>> {
    let ids = id.strip_prefix(END_SESSIONS_ENTRY)?;
    Some(ids.split(',').filter(|one| !one.is_empty()).collect())
}

/// The question asked before ending `count` sessions together, while any of them is working or
/// waiting (`busy`); `None` when none is.
pub fn end_sessions_prompt(count: usize, busy: bool, language: &str) -> Option<Prompt> {
    busy.then(|| Prompt {
        title: strings::format(
            language,
            key::DIALOG_END_SESSIONS_TITLE,
            &[("count", &count.to_string())],
        ),
        message: Some(strings::text(language, key::DIALOG_END_SESSIONS_BUSY).to_owned()),
        value: None,
        buttons: Some(Buttons {
            action: strings::text(language, key::DIALOG_END_SESSIONS_ACTION),
            cancel: strings::text(language, key::ACCOUNT_CANCEL),
        }),
        destructive: true,
        secret: false,
        code: None,
    })
}

// MARK: A tab's menu

/// The entry of a tab's menu that closes it.
pub const CLOSE_TAB_ENTRY: &str = "close-tab";
/// The tab menu entry that reopens the most recently closed tab.
pub const REOPEN_CLOSED_TAB_ENTRY: &str = "reopen-closed-tab";

const PIN_WIDGET: &str = "pin-widget";
const REMOVE_WIDGET: &str = "remove-widget";

/// The shell registers menu keys at launch. Keep the command hidden and disabled
/// until a pin exists, even if the first one is added later.
fn widgets_entry(state: &BarState) -> Entry {
    let words = if state.widgets_hidden == Some(true) {
        key::MENU_SHOW_WIDGETS
    } else {
        key::MENU_HIDE_WIDGETS
    };
    let item = Entry::item("widgets", strings::text(state.language, words)).keys(WIDGET_KEYS);
    if state.widgets_hidden.is_some() {
        item.enabled(state.folder_shows)
    } else {
        item.enabled(false).hidden()
    }
}

/// Moving and sizing the widgets by hand. Holding one down begins it too, which nothing on
/// screen says, so it is here.
fn edit_widgets_entry(state: &BarState) -> Entry {
    let words = if state.widgets_edited {
        key::MENU_EDIT_WIDGETS_DONE
    } else {
        key::MENU_EDIT_WIDGETS
    };
    let item = Entry::item("edit-widgets", strings::text(state.language, words));
    if state.widgets_hidden.is_some() {
        item.enabled(state.folder_shows)
    } else {
        item.enabled(false).hidden()
    }
}

fn widget_entry(action: WidgetAction, language: &str) -> Entry {
    let (id, words, glyph) = match action {
        WidgetAction::Pin => (PIN_WIDGET, key::MENU_PIN_WIDGET, Glyph::SquaresFour),
        WidgetAction::Remove => (REMOVE_WIDGET, key::MENU_REMOVE_WIDGET, Glyph::Close),
        WidgetAction::Full => (PIN_WIDGET, key::MENU_WIDGETS_FULL, Glyph::SquaresFour),
    };
    Entry::item(id, strings::text(language, words))
        .icon(glyph)
        .enabled(action != WidgetAction::Full)
}

/// The file a tab shows, as its menu is about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabFile {
    pub widget: Option<WidgetAction>,
}

/// A tab's context menu: for a tab that shows a `file`, its widget's entry, Copy and Share…, as
/// the file's row in the tree has them; then Close tab, enabled for a tab that is there, and
/// Reopen closed tab with its shortcut, enabled while a closed tab is remembered. Where the
/// system has no share sheet the file is shown in its folder instead, to send from there. Words
/// alone, as a text's menu is, so they line up. At least 160 pt wide.
pub fn tab_menu(
    closable: bool,
    reopenable: bool,
    file: Option<TabFile>,
    desktop: Desktop,
    language: &str,
) -> Menu {
    let mut entries = Vec::new();
    if let Some(file) = file {
        if let Some(action) = file.widget {
            entries.extend([widget_entry(action, language), Entry::separator()]);
        }
        entries.extend(sending_entries(desktop, language));
        if !desktop.shares() {
            entries.push(reveal_entry(desktop, language));
        }
        entries.push(Entry::separator());
    }
    entries.extend([
        Entry::item(
            CLOSE_TAB_ENTRY,
            strings::text(language, key::TITLE_BAR_CLOSE_TAB),
        )
        .enabled(closable),
        Entry::item(
            REOPEN_CLOSED_TAB_ENTRY,
            strings::text(language, key::TITLE_BAR_REOPEN_CLOSED_TAB),
        )
        .keys(REOPEN_CLOSED_TAB_KEYS)
        .enabled(reopenable),
    ]);
    for entry in &mut entries {
        entry.icon = None;
    }
    Menu::new("", entries).wide(160.0)
}

/// The context menu of a table cell in `row` of a `columns`-wide table: add or remove rows and
/// columns. The header row and a table's last column cannot be removed.
pub fn page_table_menu(row: usize, columns: usize, language: &str) -> Menu {
    let say = |key: Key| strings::text(language, key);
    Menu::new(
        "",
        vec![
            Entry::item("add-row", say(key::MENU_ADD_ROW_BELOW)),
            Entry::item("add-column", say(key::MENU_ADD_COLUMN)),
            Entry::separator(),
            Entry::item("delete-row", say(key::MENU_DELETE_ROW))
                .enabled(row > 0)
                .destructive(),
            Entry::item("delete-column", say(key::MENU_DELETE_COLUMN))
                .enabled(columns > 1)
                .destructive(),
        ],
    )
}

/// The action of a table cell menu entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageTableCommand {
    AddRow,
    AddColumn,
    DeleteRow,
    DeleteColumn,
}

pub fn page_table_command(id: &str) -> Option<PageTableCommand> {
    Some(match id {
        "add-row" => PageTableCommand::AddRow,
        "add-column" => PageTableCommand::AddColumn,
        "delete-row" => PageTableCommand::DeleteRow,
        "delete-column" => PageTableCommand::DeleteColumn,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    /// The label on `prompt`'s action button.
    fn action_of(prompt: &Prompt) -> &'static str {
        prompt.buttons.expect("the dialog has buttons").action
    }

    use super::*;

    pub(super) fn titles(menu: &Menu) -> Vec<String> {
        menu.entries
            .iter()
            .filter(|entry| !entry.hidden)
            .map(|entry| match entry.kind {
                Kind::Separator => "-".to_owned(),
                _ => entry.title.clone(),
            })
            .collect()
    }

    #[test]
    fn a_locked_file_asks_for_its_password_in_a_secret_field() {
        let first = unlock_prompt("Report.pdf", false, "en");
        assert_eq!(first.title, "“Report.pdf” is locked");
        assert_eq!(
            first.message.as_deref(),
            Some("Type its password to open it.")
        );
        assert_eq!(
            (first.value.as_deref(), first.secret, action_of(&first)),
            (Some(""), true, "Open")
        );
        let again = unlock_prompt("Report.pdf", true, "en");
        assert_eq!(
            again.message.as_deref(),
            Some("That password didn’t open it. Try again.")
        );
    }

    #[test]
    fn terminals_selected_together_are_offered_open() {
        let terminal = |id: &str| File {
            terminal: true,
            ..file(id, None)
        };
        let together = file_menu(&[terminal("a"), terminal("b")], Desktop::Mac, "en");
        assert!(together.find("open").is_some());
        let mixed = file_menu(&[terminal("a"), file("b", None)], Desktop::Mac, "en");
        assert!(mixed.find("open").is_none());
    }

    fn file(id: &str, protection: Option<&'static str>) -> File {
        File {
            widget: None,
            icons: Some(crate::settings::icons::Choice {
                kind: ".txt".into(),
                ..Default::default()
            }),
            id: id.to_owned(),
            title: format!("{id}.txt"),
            protection,
            beside: Beside::TakesFiles,
            terminal: false,
            running: false,
            folder: false,
        }
    }

    /// Whether no separator leads, trails or doubles up, in the menu or any submenu.
    pub(super) fn separators_are_tidy(menu: &Menu) -> bool {
        let separator = |entry: &Entry| entry.kind == Kind::Separator;
        let tidy = !menu.entries.first().is_some_and(separator)
            && !menu.entries.last().is_some_and(separator)
            && !menu
                .entries
                .windows(2)
                .any(|pair| separator(&pair[0]) && separator(&pair[1]));
        tidy && menu
            .entries
            .iter()
            .filter_map(|entry| entry.submenu.as_ref())
            .all(separators_are_tidy)
    }

    pub(super) const STATE: BarState = BarState {
        update_label: "Check for Updates…",
        update_enabled: true,
        folder_shows: true,
        drive_changeable: true,
        sidebar_hidden: false,
        widgets_hidden: None,
        widgets_edited: false,
        open_widget: None,
        shown_as_text: None,
        text_is_details: false,
        turns: false,
        web: None,
        locates: true,
        phones: &[],
        links: true,
        stays: None,
        files: NO_FILES,
        sends: text::Sends {
            looks_up: true,
            translates: true,
            shares: true,
        },
        desktop: Desktop::Mac,
        language: "en",
    };

    /// A tree with nothing selected.
    const NO_FILES: BarFiles = BarFiles {
        count: 0,
        folder: false,
        icons: None,
    };

    /// The titles of the File menu's items that are on, in a bar of `state`.
    fn file_items_on(state: BarState) -> Vec<String> {
        menu_bar(state)[1]
            .entries
            .iter()
            .filter(|entry| entry.kind == Kind::Item && entry.enabled)
            .map(|entry| entry.title.clone())
            .collect()
    }

    #[test]
    fn the_file_menu_offers_the_trees_commands_for_what_is_selected() {
        let selected = |count, folder| BarState {
            files: BarFiles {
                count,
                folder,
                ..NO_FILES
            },
            ..STATE
        };
        // With nothing selected, what makes a file or brings one in.
        let making = ["New page", "New folder", "New session", "Import…"];
        assert_eq!(file_items_on(STATE), making);
        // One file takes every command; Change Icon waits for the icons it can be given.
        let any = [
            "Compress",
            "Duplicate",
            "Share…",
            "Show in Finder",
            "Move to Trash",
        ];
        let one: Vec<&str> = [&making[..], &["Open in New Tab", "Rename"], &any].concat();
        assert_eq!(file_items_on(selected(1, false)), one);
        // A folder shows in no tab of its own, and several files have no one name.
        let folder: Vec<&str> = [&making[..], &["Rename"], &any].concat();
        assert_eq!(file_items_on(selected(1, true)), folder);
        assert_eq!(
            file_items_on(selected(3, false)),
            [&making[..], &any].concat()
        );
        // A selection that is out of sight is not acted on: New session alone stays.
        for unseen in [
            BarState {
                sidebar_hidden: true,
                ..selected(1, false)
            },
            BarState {
                folder_shows: false,
                ..selected(1, false)
            },
        ] {
            assert_eq!(file_items_on(unseen), ["New session"]);
        }
        // Linux has no share sheet, and each desktop names its own file manager.
        let linux = file_items_on(BarState {
            desktop: Desktop::Linux,
            ..selected(2, false)
        });
        assert_eq!(
            linux[4..],
            ["Compress", "Duplicate", "Show in Folder", "Move to Trash"]
        );
    }

    #[test]
    fn every_file_menu_item_runs_a_command_of_the_tree() {
        let choice = crate::settings::icons::Choice::default();
        let bar = menu_bar(BarState {
            files: BarFiles {
                count: 1,
                folder: false,
                icons: Some(&choice),
            },
            ..STATE
        });
        assert_eq!(bar[1].title, "File");
        fn ids(menu: &Menu, said: &mut Vec<String>) {
            for entry in &menu.entries {
                match &entry.submenu {
                    Some(submenu) => ids(submenu, said),
                    None if entry.kind == Kind::Item => said.push(entry.id.clone()),
                    None => {}
                }
            }
        }
        let mut said = Vec::new();
        ids(&bar[1], &mut said);
        assert_eq!(
            said[..7],
            [
                "file:new-page",
                "file:new-folder",
                START_TERMINAL_ENTRY,
                "file:import",
                "file:open-new-tab",
                "file:rename",
                "file:icon:reset",
            ]
        );
        assert_eq!(said.last().map(String::as_str), Some("file:trash"));
        for id in said.iter().filter(|id| *id != START_TERMINAL_ENTRY) {
            assert!(
                matches!(bar_command(id), Some(BarCommand::File(_))),
                "{id} runs nothing"
            );
        }
        assert_eq!(
            bar_command("file:rename"),
            Some(BarCommand::File(FolderCommand::Rename))
        );
        assert!(matches!(
            bar_command("file:icon:reset"),
            Some(BarCommand::File(FolderCommand::Icon(_)))
        ));
        // Change Icon is an item that is off until one file with icons to choose is selected.
        let none = menu_bar(STATE);
        let icon = none[1].find("file:icon").expect("Change Icon");
        assert!(!icon.enabled && icon.submenu.is_none());
        assert_eq!(bar_command("file:nothing"), None);
    }

    #[test]
    fn a_paired_phone_is_listed_to_forget_and_its_item_names_it_by_key() {
        let northroom = |state| menu_bar(state).remove(0);
        let has_forget = |menu: &Menu| {
            menu.entries
                .iter()
                .any(|entry| entry.title == "Forget Device")
        };
        assert!(!has_forget(&northroom(STATE)));

        let phones = [crate::remote::app::Paired {
            key: [7; 32],
            name: "Kitchen iPhone".to_owned(),
            connected: false,
            shown: false,
            seen: None,
        }];
        let menu = northroom(BarState {
            phones: &phones,
            ..STATE
        });
        let forget = menu
            .entries
            .iter()
            .find(|entry| entry.title == "Forget Device")
            .and_then(|entry| entry.submenu.as_ref())
            .expect("a menu of the paired phones");
        assert_eq!(titles(forget), ["Kitchen iPhone"]);
        assert_eq!(
            bar_command(&forget.entries[0].id),
            Some(BarCommand::ForgetPhone([7; 32]))
        );
        assert_eq!(bar_command("forget-phone:not-a-key"), None);
        assert!(separators_are_tidy(&menu));
    }

    #[test]
    fn what_the_rules_forbid_is_not_offered_and_one_item_is_left_to_say_so() {
        let titled = |links| {
            let mut titles = titles(&menu_bar(BarState { links, ..STATE }).remove(0));
            titles.retain(|title| title.starts_with("Connect"));
            titles
        };
        assert_eq!(titled(true), ["Connect Device…", "Connect Over SSH…"]);
        assert_eq!(titled(false), ["Connect Device…"]);
        let told = closed_prompt(&northroom_link::rules::Closed::ByRule, "en");
        assert_eq!(told.title, "Turned off by your company");
        assert!(
            told.buttons.is_none() && told.value.is_none(),
            "it asks nothing"
        );
    }

    #[test]
    fn search_finds_what_the_menu_bar_alone_offers_and_nothing_that_is_off_or_found_already() {
        let phones = [crate::remote::app::Paired {
            key: [7; 32],
            name: "Kitchen iPhone".to_owned(),
            connected: false,
            shown: false,
            seen: None,
        }];
        let found = |state| crate::commands::menu_commands(&menu_bar(state));
        let titles = |state| -> Vec<String> {
            let found = found(state).into_iter();
            found.map(|command| command.title).collect()
        };
        let state = BarState {
            phones: &phones,
            stays: Some(true),
            ..STATE
        };
        // A person who looks for pairing by name finds it and all that goes with it.
        assert_eq!(
            titles(state)[..7],
            [
                "Check for Updates…",
                "Settings…",
                "Keyboard Shortcuts…",
                "Connect Device…",
                "Connect Over SSH…",
                "Stay Reachable When Closed",
                "Forget Device: Kitchen iPhone",
            ]
        );
        for command in found(state) {
            let item = crate::commands::menu_item_of(&command.id).expect("a menu item");
            assert!(
                bar_command(item).is_some(),
                "{} runs nothing",
                command.title
            );
            assert_ne!(palette_command(&command.id), bar_command(item));
        }
        let glyph = |stays| {
            let mut found = found(BarState { stays, ..state }).into_iter();
            let stay = found.find(|command| command.title == "Stay Reachable When Closed");
            stay.map(|command| command.glyph)
        };
        assert_eq!(glyph(Some(true)), Some(Glyph::Check), "it says it is on");
        assert_eq!(glyph(Some(false)), Some(Glyph::Monitor));
        assert_eq!(glyph(None), None);

        // Off in the menu, not in search. Search has the folder, a new session and itself.
        let busy = titles(BarState {
            update_enabled: false,
            ..STATE
        });
        assert!(!busy.iter().any(|title| title == "Check for Updates…"));
        for twice in ["Change Folder…", "New session", "Search…", "Rotate Left"] {
            assert!(!busy.iter().any(|title| title == twice), "{twice}");
        }
    }

    #[test]
    fn a_shortcut_reads_as_its_system_writes_it() {
        for (shortcut, on_a_mac, elsewhere) in [
            (HIDDEN_FILES_KEYS, "⌘⇧.", "Ctrl+Shift+."),
            (Shortcut::command('1'), "⌘1", "Ctrl+1"),
            (
                Shortcut::with('v', COMMAND | OPTION | SHIFT),
                "⌘⌥⇧V",
                "Ctrl+Alt+Shift+V",
            ),
            (Shortcut::with(DELETE_KEY, 0), "Del", "Del"),
        ] {
            assert_eq!(shortcut.written(&ON_A_MAC), on_a_mac);
            assert_eq!(shortcut.written(&ELSEWHERE), elsewhere);
        }
        let full = Shortcut::with('f', COMMAND | CONTROL);
        assert_eq!(full.written(&ON_A_MAC), "⌘⌃F");
    }

    #[test]
    fn the_command_that_shows_a_file_another_way_names_what_it_shows_or_hides() {
        let named = |shown_as_text, text_is_details| {
            let bar = menu_bar(BarState {
                shown_as_text,
                text_is_details,
                ..STATE
            });
            bar[3].find("source").expect("the entry").title.clone()
        };
        assert_eq!(named(Some(false), false), "Show Source");
        assert_eq!(named(Some(true), false), "Hide Source");
        assert_eq!(named(Some(false), true), "Show Details");
        assert_eq!(named(Some(true), true), "Hide Details");
    }

    #[test]
    fn a_web_tabs_items_are_on_only_where_they_can_act() {
        let entry = |state: BarState, id: &str| menu_bar(state)[3].find(id).cloned().expect(id);
        let elsewhere = STATE;
        let blank = BarState {
            web: Some(false),
            ..STATE
        };
        let page = BarState {
            web: Some(true),
            ..STATE
        };
        let picture = BarState {
            turns: true,
            ..STATE
        };
        assert_eq!(entry(elsewhere, "open-location").enabled, crate::web::TABS);
        assert!(
            !entry(picture, "open-location").enabled,
            "⌘L turns a picture that can be turned"
        );
        assert!(!entry(elsewhere, "find-in-page").enabled, "no web page");
        assert!(entry(blank, "find-in-page").enabled && entry(page, "find-in-page").enabled);
        // They draw the app larger where there is no web page to.
        for id in ["zoom-in", "zoom-in-plain", "zoom-out", "actual-size"] {
            assert!([elsewhere, blank, page].map(|state| entry(state, id).enabled) == [true; 3]);
        }
        assert!(
            !entry(blank, "open-in-browser").enabled,
            "a page with no address yet"
        );
        assert_eq!(entry(page, "open-in-browser").enabled, crate::web::TABS);
        assert_eq!(bar_command("open-location"), Some(BarCommand::OpenLocation));
        assert_eq!(bar_command("find-in-page"), Some(BarCommand::FindInPage));
        for (id, step) in [
            ("zoom-in", Step::Closer),
            ("zoom-in-plain", Step::Closer),
            ("zoom-out", Step::Farther),
            ("actual-size", Step::Actual),
        ] {
            assert_eq!(bar_command(id), Some(BarCommand::Zoom(step)));
        }
        assert_eq!(
            bar_command("open-in-browser"),
            Some(BarCommand::OpenInBrowser)
        );
    }

    #[test]
    fn the_view_menu_can_pin_an_open_widget_without_intercepting_the_pages_own_menu() {
        for (action, id) in [
            (WidgetAction::Pin, "pin-widget"),
            (WidgetAction::Remove, "remove-widget"),
        ] {
            let menus = menu_bar(BarState {
                open_widget: Some(action),
                ..STATE
            });
            let view = menus
                .iter()
                .find(|menu| menu.find("sidebar").is_some())
                .unwrap();
            assert!(view.find(id).unwrap().enabled);
            assert_eq!(bar_command(id), Some(BarCommand::Widget(action)));
            assert!(menu_bar(STATE).iter().all(|menu| menu.find(id).is_none()));
        }
    }

    #[test]
    fn view_only_offers_to_hide_or_show_widgets_once_there_are_pins() {
        let title = |widgets_hidden| {
            menu_bar(BarState {
                widgets_hidden,
                ..STATE
            })
            .iter()
            .find_map(|menu| menu.find("widgets"))
            .filter(|entry| !entry.hidden)
            .map(|entry| entry.title.clone())
        };
        assert_eq!(title(None), None);
        assert_eq!(title(Some(false)).as_deref(), Some("Hide Widgets"));
        assert_eq!(title(Some(true)).as_deref(), Some("Show Widgets"));
        assert_eq!(bar_command("widgets"), Some(BarCommand::ToggleWidgets));
        let edits = |widgets_hidden, widgets_edited| {
            let state = BarState {
                widgets_hidden,
                widgets_edited,
                ..STATE
            };
            let menus = menu_bar(state);
            let entry = menus.iter().find_map(|menu| menu.find("edit-widgets"));
            let entry = entry.filter(|entry| !entry.hidden)?;
            Some(entry.title.clone())
        };
        assert_eq!(edits(None, false), None);
        assert_eq!(edits(Some(true), false).as_deref(), Some("Edit Widgets"));
        assert_eq!(
            edits(Some(false), true).as_deref(),
            Some("Finish Editing Widgets")
        );
        assert_eq!(bar_command("edit-widgets"), Some(BarCommand::EditWidgets));
        let menus = menu_bar(STATE);
        let shortcut = menus.iter().find_map(|menu| menu.find("widgets")).unwrap();
        assert!(shortcut.hidden && !shortcut.enabled);
        assert_eq!(shortcut.key, "b");
        assert_eq!(shortcut.held, COMMAND | OPTION);
    }

    #[test]
    fn the_menu_bar_lists_every_item_in_order() {
        let bar = menu_bar(STATE);
        let shown: Vec<String> = bar
            .iter()
            .map(|menu| format!("{}: {}", menu.title, titles(menu).join(" | ")))
            .collect();
        // Web tabs' items show only where there are web tabs (ADR-0028).
        let view = if crate::web::TABS {
            "View: Search… | Open Location… | - | Hide Sidebar | - | Reload | Open in Default Browser | Show Source | Rotate Left | Rotate Right | - | Zoom In | Zoom Out | Actual Size | - | Toggle Full Screen"
        } else {
            "View: Search… | - | Hide Sidebar | - | Reload | Show Source | Rotate Left | Rotate Right | - | Zoom In | Zoom Out | Actual Size | - | Toggle Full Screen"
        };
        assert_eq!(
            shown,
            [
                "Northroom: About Northroom | Check for Updates… | - | Settings… | Keyboard Shortcuts… | Change Folder… | Connect Device… | Connect Over SSH… | - | Services | - | Hide Northroom | Hide Others | Show All | - | Quit Northroom",
                "File: New page | New folder | New session | Import… | - | Open in New Tab | - | Rename | Change Icon | Compress | Duplicate | - | Share… | Show in Finder | - | Move to Trash",
                "Edit: Undo | Redo | - | Cut | Copy | Paste | Paste and Match Style | Delete | Select All | - | Look Up | Translate | Share… | - | Speech",
                view,
                "Window: Minimize | Zoom | - | Bring All to Front",
                "Help: Open Diagnostic Logs | Acknowledgments | - | Northroom Help",
            ]
        );
        assert_eq!(
            (bar[4].role, bar[5].role),
            (MenuRole::Window, MenuRole::Help)
        );
        assert_eq!(bar[0].entries[9].role, Role::Services);
    }

    #[test]
    fn a_session_is_shown_by_its_entry_and_the_menu_bar_icon_lists_the_waiting_ones() {
        use crate::sessions::Running;
        use crate::terminal::activity::Activity;
        let session = |id: &str, name: &str, activity| Running {
            id: id.to_owned(),
            name: name.to_owned(),
            folder: "Drive".to_owned(),
            doing: String::new(),
            agent: String::new(),
            question: String::new(),
            activity,
        };
        let running = [
            session("b", "Bookkeeping", Activity::Working),
            session("o", "Outreach", Activity::NeedsYou),
        ];
        assert_eq!(session_entry_of("o"), "session:o");
        assert_eq!(session_entry("session:o"), Some("o"));
        assert_eq!(session_entry("next-session"), None);
        assert_eq!(
            bar_command("start-terminal"),
            Some(BarCommand::StartTerminal)
        );
        assert_eq!(
            bar_command("next-session"),
            Some(BarCommand::ShowNextSession)
        );
        // The menu bar icon's menu lists the waiting sessions above its own rows.
        let tray = tray("Check for Updates…", true, &running, "en");
        assert_eq!(
            titles(&tray)[..3],
            ["Outreach · Needs you", "-", "Open Northroom"]
        );
        assert_eq!(tray.entries[0].id, "session:o");
    }

    #[test]
    fn a_sessions_list_row_s_menu_opens_it_in_a_tab_or_ends_it() {
        let menu = listed_session_menu("t1", "en");
        assert_eq!(titles(&menu), ["Open in New Tab", "End Session"]);
        assert_eq!(session_tab_entry(&menu.entries[0].id), Some("t1"));
        // End Session is the X's own entry, which asks first while the agent works.
        assert_eq!(end_session_entry(&menu.entries[1].id), Some("t1"));
        assert_eq!(session_tab_entry(&menu.entries[1].id), None);
        assert_eq!(session_tab_entry("session:t1"), None);
    }

    #[test]
    fn rows_selected_together_end_together_after_one_question_while_any_is_busy() {
        let one = listed_sessions_menu(&["t1".to_owned()], "en");
        assert_eq!(titles(&one), ["Open in New Tab", "End Session"]);
        let three: Vec<String> = ["t1", "t2", "t3"].map(str::to_owned).into();
        let menu = listed_sessions_menu(&three, "en");
        assert_eq!(titles(&menu), ["End 3 Sessions"]);
        assert_eq!(
            end_sessions_entry(&menu.entries[0].id),
            Some(vec!["t1", "t2", "t3"])
        );
        assert_eq!(end_sessions_entry("end-session:t1"), None);
        assert!(end_sessions_prompt(3, false, "en").is_none());
        let asked = end_sessions_prompt(3, true, "en").expect("asks while one is busy");
        assert_eq!(asked.title, "End 3 sessions?");
        assert!(asked.destructive);
    }

    /// Every key of the menu bar.
    #[test]
    fn the_menu_bar_keeps_every_key() {
        let mut keys = Vec::new();
        fn walk(menu: &Menu, keys: &mut Vec<String>) {
            for entry in &menu.entries {
                if !entry.key.is_empty() {
                    keys.push(format!("{} {} {}", entry.title, entry.key, entry.held));
                }
                if let Some(submenu) = &entry.submenu {
                    walk(submenu, keys);
                }
            }
        }
        menu_bar(STATE)
            .iter()
            .for_each(|menu| walk(menu, &mut keys));
        assert_eq!(
            keys,
            [
                "Settings… , 1",
                "Hide Northroom h 1",
                "Hide Others h 5",
                "Quit Northroom q 1",
                "New session n 1",
                "Undo z 1",
                "Redo z 9",
                "Cut x 1",
                "Copy c 1",
                "Paste v 1",
                "Paste and Match Style v 13",
                "Select All a 1",
                "Search… k 1",
                "Open Location… l 1",
                "Hide Sidebar s 5",
                "Hide Widgets b 5",
                "Reload r 1",
                "Show Source u 5",
                "Rotate Left l 1",
                "Rotate Right l 5",
                "Zoom In + 1",
                "Zoom Out - 1",
                "Actual Size 0 1",
                "Toggle Full Screen f 3",
                "Show or Hide Hidden Files . 9",
                "Home t 1",
                "Close Tab w 1",
                "Reopen Closed Tab t 9",
                "Back [ 1",
                "Forward ] 1",
                "Next Session That Needs You u 9",
                "Find… f 1",
                "Zoom In = 1",
                "Computer 1 1 1",
                "Computer 2 2 1",
                "Computer 3 3 1",
                "Computer 4 4 1",
                "Computer 5 5 1",
                "Computer 6 6 1",
                "Computer 7 7 1",
                "Computer 8 8 1",
                "Computer 9 9 1",
                "Minimize m 1",
            ]
        );
    }

    #[test]
    fn the_sidebar_item_follows_the_sidebar_and_the_update_item_its_status() {
        let bar = menu_bar(STATE);
        let sidebar = |bar: &[Menu]| {
            bar[3]
                .find("sidebar")
                .map(|entry| (entry.title.clone(), entry.enabled))
                .expect("entry")
        };
        assert_eq!(sidebar(&bar), ("Hide Sidebar".to_owned(), true));
        let hidden = menu_bar(BarState {
            sidebar_hidden: true,
            ..STATE
        });
        assert_eq!(sidebar(&hidden), ("Show Sidebar".to_owned(), true));
        let settings = menu_bar(BarState {
            folder_shows: false,
            ..STATE
        });
        assert!(!sidebar(&settings).1, "no sidebar while settings show");
        let busy = menu_bar(BarState {
            update_label: "Downloading Update…",
            update_enabled: false,
            ..STATE
        });
        let updates = busy[0].find("updates").expect("updates");
        assert_eq!(
            (updates.title.as_str(), updates.enabled),
            ("Downloading Update…", false)
        );
        assert_eq!(bar_command("close-tab"), Some(BarCommand::CloseTab));
        assert_eq!(bar_command("sidebar"), Some(BarCommand::ToggleSidebar));
        assert_eq!(
            bar_command("acknowledgements"),
            Some(BarCommand::OpenAcknowledgements)
        );
        assert_eq!(bar_command("nothing"), None);
        assert_eq!(
            palette_command("drive.toggle-hidden-files"),
            Some(BarCommand::ToggleHiddenFiles)
        );
        // A check that names its own drive cannot change it.
        assert_eq!(bar_command("change-drive"), Some(BarCommand::ChooseDrive));
        assert_eq!(
            palette_command("drive.change-folder"),
            Some(BarCommand::ChooseDrive)
        );
        let fixed = menu_bar(BarState {
            drive_changeable: false,
            ..STATE
        });
        assert!(!fixed[0].find("change-drive").expect("the entry").enabled);
    }

    #[test]
    fn the_tray_follows_the_update_as_the_menu_bar_does() {
        let tray = tray("Install Downloaded Update…", true, &[], "en");
        assert_eq!(
            titles(&tray),
            [
                "Open Northroom",
                "-",
                "Install Downloaded Update…",
                "Quit Northroom"
            ]
        );
        assert_eq!(tray.entries[3].shortcut, Shortcut::command('q').text());
        assert!(
            !self::tray("Checking for Updates…", false, &[], "en")
                .find("updates")
                .expect("updates")
                .enabled
        );
        assert_eq!(bar_command("open"), Some(BarCommand::ShowWindow));
    }

    /// The file menu of one file.
    fn card_menu(file: &File, desktop: Desktop, language: &str) -> Menu {
        file_menu(std::slice::from_ref(file), desktop, language)
    }

    #[test]
    fn a_files_menu_is_grouped_and_ordered_as_finders() {
        let picture = file("sky", None);
        let menu = card_menu(&picture, Desktop::Mac, "en");
        assert_eq!(
            titles(&menu),
            [
                "Open",
                "Open in New Tab",
                "-",
                "Move to Trash",
                "-",
                "Rename",
                "Change Icon",
                "Compress",
                "Duplicate",
                "-",
                "Copy",
                "Share…",
                "Show in Finder",
            ]
        );
        assert!(separators_are_tidy(&menu));
        assert!(
            menu.entries
                .iter()
                .filter(|entry| entry.kind == Kind::Item)
                .all(|entry| entry.icon.is_some() && entry.shortcut.is_empty()),
            "every entry has its glyph, so the words line up, and none shows keys, as Finder's"
        );
        assert!(menu.find("trash").expect("trash").destructive);
    }

    #[test]
    fn a_protected_card_still_reads_and_says_why_it_takes_no_change() {
        let protected = card_menu(&file("Library", Some("protected")), Desktop::Mac, "en");
        assert_eq!(
            titles(&protected),
            [
                "Open",
                "Open in New Tab",
                "-",
                "Move to Trash",
                "-",
                "Rename",
                "Change Icon",
                "Compress",
                "Duplicate",
                "-",
                "Copy",
                "Share…",
                "Show in Finder",
                "-",
                "protected",
            ]
        );
        assert!(separators_are_tidy(&protected));
        let enabled = |id: &str| protected.find(id).expect(id).enabled;
        assert_eq!(
            [
                "rename",
                "trash",
                "duplicate",
                "compress",
                "copy",
                "share",
                "reveal"
            ]
            .map(enabled),
            [false, false, true, true, true, true, true],
            "what only reads a protected file stays usable"
        );
    }

    #[test]
    fn each_desktop_names_its_file_manager_and_linux_has_no_share() {
        let reveal = |desktop| {
            let menu = card_menu(&file("a", None), desktop, "en");
            assert!(separators_are_tidy(&menu));
            (
                menu.find("reveal").expect("reveal").title.clone(),
                menu.find("share").is_some(),
            )
        };
        assert_eq!(reveal(Desktop::Mac), ("Show in Finder".to_owned(), true));
        assert_eq!(
            reveal(Desktop::Windows),
            ("Show in File Explorer".to_owned(), true)
        );
        assert_eq!(reveal(Desktop::Linux), ("Show in Folder".to_owned(), false));
        let linux = file_menu(&[file("a", None)], Desktop::Linux, "en");
        assert_eq!(
            titles(&linux)[9..],
            ["-", "Copy", "Show in Folder"],
            "Copy and the reveal go together with no Share"
        );
        assert!(separators_are_tidy(&linux));
        assert_eq!(
            Desktop::this() == Desktop::Linux,
            cfg!(not(any(target_os = "macos", target_os = "windows")))
        );
    }

    #[test]
    fn a_rows_menu_is_about_the_group_it_is_part_of() {
        let selected = ["a".to_owned(), "b".to_owned()];
        assert_eq!(menu_group("b", &selected), ["a", "b"]);
        assert_eq!(
            menu_group("c", &selected),
            ["c"],
            "a row outside the group is about itself"
        );
        assert_eq!(menu_group("a", &selected[..1]), ["a"]);

        let one = file_menu(&[file("a", None)], Desktop::Mac, "en");
        assert_eq!(
            titles(&one),
            [
                "Open",
                "Open in New Tab",
                "-",
                "Move to Trash",
                "-",
                "Rename",
                "Change Icon",
                "Compress",
                "Duplicate",
                "-",
                "Copy",
                "Share…",
                "Show in Finder",
            ],
            "it names neither the file nor how many, as Finder's does not"
        );
        assert!(separators_are_tidy(&one));
        assert_eq!(
            (one.min_width, one.entries[0].icon),
            (192.0, Some(Glyph::FolderOpen))
        );
        let group = file_menu(
            &[file("a", None), file("b", Some("protected"))],
            Desktop::Mac,
            "en",
        );
        assert_eq!(
            titles(&group),
            [
                "Move to Trash",
                "-",
                "Compress",
                "Duplicate",
                "-",
                "Copy",
                "Share…",
                "Show in Finder",
                "-",
                "protected",
            ]
        );
        assert!(separators_are_tidy(&group));
        assert!(
            !group.find("trash").expect("trash").enabled,
            "one protected file keeps the group out of the trash"
        );
        assert!(group.find("duplicate").expect("duplicate").enabled);
    }

    #[test]
    fn compress_writes_beside_the_first_file_only_where_its_folder_takes_files() {
        let compress = |menu: &Menu| menu.find("compress").expect("compress").enabled;
        let mut kept = file("a", None);
        kept.beside = Beside::Protected;
        assert!(!compress(&card_menu(&kept, Desktop::Mac, "en")));
        assert!(!compress(&file_menu(
            &[kept.clone(), file("b", None)],
            Desktop::Mac,
            "en"
        )));
        assert!(compress(&file_menu(
            &[file("b", None), kept],
            Desktop::Mac,
            "en"
        )));
        let free = card_menu(&file("a", Some("protected")), Desktop::Mac, "en");
        assert!(compress(&free), "a protected file is read, not changed");
        assert_eq!(
            (
                free.find("compress").expect("compress").shortcut.as_str(),
                folder_command("compress")
            ),
            ("", Some(FolderCommand::Compress)),
            "no keys"
        );
    }

    #[test]
    fn a_protected_folder_makes_nothing_new() {
        let open = background_menu(None, Clipboard::Files, "en");
        assert_eq!(
            titles(&open),
            [
                "New page",
                "New folder",
                "New session",
                "-",
                "Import…",
                "Paste",
            ]
        );
        assert!(separators_are_tidy(&open));
        // Each entry has a picture of its own: Import and Paste, New page, folder and session.
        let icons: Vec<Glyph> = open.entries.iter().filter_map(|entry| entry.icon).collect();
        let distinct: std::collections::HashSet<Glyph> = icons.iter().copied().collect();
        assert_eq!(icons.len(), distinct.len());
        let paste = open.find("paste").expect("paste");
        assert_eq!(
            (paste.enabled, paste.shortcut.as_str(), paste.icon),
            (true, "", Some(Glyph::ClipboardPaste))
        );
        let nothing_to_paste = background_menu(None, Clipboard::Other, "en");
        assert!(
            !nothing_to_paste.find("paste").expect("paste").enabled,
            "Paste waits for files on the clipboard"
        );
        let terminal = open.find("new-terminal").expect("new terminal");
        assert_eq!(
            (terminal.submenu.is_none(), terminal.icon),
            (true, Some(Glyph::TerminalPlus)),
            "one kind of terminal, with nothing to choose"
        );
        assert_eq!(open.min_width, 176.0);
        let protected = background_menu(Some("protected"), Clipboard::Files, "en");
        assert_eq!(titles(&protected), ["New page", "New folder"]);
        assert!(protected.entries[..2].iter().all(|entry| !entry.enabled));
    }

    #[test]
    fn a_folder_menus_ids_say_what_to_do() {
        assert_eq!(
            folder_command("new-terminal"),
            Some(FolderCommand::NewTerminal)
        );
        assert_eq!(folder_command("import"), Some(FolderCommand::Import));
        assert_eq!(folder_command("view:2"), None, "the drive has one view");
        assert_eq!(folder_command("sort:4"), None, "the tree has one order");
        assert_eq!(
            [
                "duplicate",
                "compress",
                "copy",
                "share",
                "reveal",
                "trash",
                "paste"
            ]
            .map(folder_command),
            [
                Some(FolderCommand::Duplicate),
                Some(FolderCommand::Compress),
                Some(FolderCommand::Copy),
                Some(FolderCommand::Share),
                Some(FolderCommand::Reveal),
                Some(FolderCommand::Trash),
                Some(FolderCommand::Paste),
            ]
        );
        // Every entry in a folder's menus maps to a command.
        let picture = file("sky", None);
        let menus = [
            card_menu(&picture, Desktop::Mac, "en"),
            file_menu(std::slice::from_ref(&picture), Desktop::Mac, "en"),
            background_menu(None, Clipboard::Files, "en"),
        ];
        for menu in &menus {
            for entry in menu.entries.iter().filter(|entry| entry.kind == Kind::Item) {
                if !entry.id.is_empty() {
                    assert!(folder_command(&entry.id).is_some(), "{}", entry.id);
                }
            }
        }
    }

    #[test]
    fn a_name_is_needed_where_one_is_asked() {
        assert_eq!(
            (
                rename_prompt("Notes", "en").title.as_str(),
                rename_prompt("Notes", "en").value.as_deref()
            ),
            ("Rename", Some("Notes"))
        );
        assert_eq!(action_of(&rename_prompt("Notes", "en")), "Save");
        assert_eq!(name_of("  Plan \n"), Some("Plan".to_owned()));
        assert_eq!(name_of(" \t\n"), None);
        assert_eq!(
            add_failed_detail("Claude Code", "en"),
            "Open Claude Code and try again."
        );
    }

    #[test]
    fn a_menu_finds_the_menu_holding_an_entry_in_itself_or_a_submenu() {
        let red = Entry::item("tag:red", "Red");
        let tags = Menu::new("Tags", vec![red]);
        let mut open = Entry::item("open", "Open");
        open.submenu = Some(tags);
        let menu = Menu::new("", vec![open]);
        assert_eq!(
            menu.holding("open").map(|menu| menu.title.as_str()),
            Some("")
        );
        assert_eq!(
            menu.holding("tag:red").map(|menu| menu.title.as_str()),
            Some("Tags")
        );
        assert!(menu.holding("nothing").is_none());
    }

    #[test]
    fn the_tray_ends_on_quit_after_a_separator() {
        let menu = tray("Check for Updates…", true, &[], "en");
        assert_eq!(bar_command(&menu.entries[3].id), Some(BarCommand::Quit));
        assert_eq!(menu.entries[3].key, "q");
        assert_eq!(menu.entries[1].kind, Kind::Separator);
        assert_eq!(menu.entries[0].check, Check::Off);
        assert!(menu.entries[0].submenu.is_none());
    }
    #[test]
    fn a_blocks_menu_copies_deletes_and_turns_words_into_other_blocks() {
        use crate::page::BlockKind;
        let paragraph = BlockKind::Paragraph {
            text: "Words".into(),
        };
        let words = page_block_menu(&paragraph, "en");
        assert_eq!(
            titles(&words),
            [
                "Duplicate",
                "Delete",
                "Turn into",
                "Text",
                "Heading 1",
                "Heading 2",
                "Heading 3",
                "Bulleted list",
                "Numbered list",
                "To-do list",
                "Quote",
                "Code"
            ]
        );
        assert_eq!(
            (words.min_width, words.icon_gap, words.quiet_labels),
            (224.0, 8.0, true)
        );
        let (duplicate, delete) = (&words.entries[0], &words.entries[1]);
        assert_eq!(
            (
                duplicate.icon,
                duplicate.shortcut.clone(),
                duplicate.key.as_str(),
                duplicate.held
            ),
            (
                Some(Glyph::CopyPlus),
                Shortcut::command('d').text(),
                "d",
                COMMAND
            )
        );
        assert_eq!(
            (delete.icon, delete.shortcut.as_str(), delete.held),
            (Some(Glyph::Trash), "Del", 0)
        );
        assert_eq!(words.entries[2].kind, Kind::Label);
        let glyphs: Vec<Option<Glyph>> =
            words.entries[3..].iter().map(|entry| entry.icon).collect();
        assert_eq!(
            glyphs,
            [
                Glyph::TextT,
                Glyph::TextHOne,
                Glyph::TextHTwo,
                Glyph::TextHThree,
                Glyph::ListBullets,
                Glyph::ListNumbers,
                Glyph::CheckSquare,
                Glyph::Quotes,
                Glyph::Code
            ]
            .map(Some)
        );
        assert_eq!(words.entries[11].id, "turn:8");
        // Code and an HTML block still turn; a divider, a table, media and a player do not.
        assert_eq!(
            page_block_menu(&BlockKind::Html { text: "<b>".into() }, "en")
                .entries
                .len(),
            12
        );
        assert_eq!(
            page_block_menu(
                &BlockKind::Code {
                    language: None,
                    text: String::new()
                },
                "en"
            )
            .entries
            .len(),
            12
        );
        for kind in [
            BlockKind::Divider,
            BlockKind::Table {
                rows: vec![vec![String::new()]],
                column_widths_px: None,
                aligns: Vec::new(),
            },
            BlockKind::Media {
                asset_id: "a".into(),
                caption: String::new(),
            },
            BlockKind::Player {
                html: "<video src=\"a.mp4\"></video>".into(),
            },
        ] {
            assert_eq!(
                titles(&page_block_menu(&kind, "en")),
                ["Duplicate", "Delete"]
            );
        }
        assert_eq!(
            page_block_command("duplicate"),
            Some(PageBlockCommand::Duplicate)
        );
        assert_eq!(page_block_command("delete"), Some(PageBlockCommand::Delete));
        assert_eq!(
            page_block_command("turn:6"),
            Some(PageBlockCommand::Turn(6))
        );
        assert_eq!(page_block_command("turn:11"), None);
        assert_eq!(page_block_command("turn:x"), None);
        assert_eq!(page_block_command("open"), None);
    }

    #[test]
    fn the_new_session_menu_lists_commands_ticks_the_one_a_press_starts_and_can_change() {
        use crate::sessions::start::{choices, Listed};
        use crate::terminal::agent::Agent;
        let own = Listed {
            commands: vec!["aider --model local".to_owned()],
            hidden: Vec::new(),
        };
        let listed = choices(&[Agent::Claude], &own, "Terminal");
        // Another computer's list is not changed from here.
        let theirs = start_menu(&listed, Some(1), StartList::AnotherComputers, "en");
        assert_eq!(
            titles(&theirs),
            ["claude", "aider --model local", "-", "Terminal"]
        );
        assert_eq!(theirs.find("start:1").expect("a row").ends, "");
        let menu = start_menu(&listed, Some(1), StartList::ThisComputers, "en");
        assert_eq!(
            titles(&menu),
            [
                "claude",
                "aider --model local",
                "-",
                "Terminal",
                "Add Agent…"
            ]
        );
        let row = |id: &str| menu.find(id).expect("a row");
        assert_eq!(row("start:1").detail, "", "a row is its command alone");
        assert_eq!(remove_start_entry(&row("start:1").ends), Some(1));
        assert_eq!(row("start:2").ends, "", "the terminal stays");
        assert_eq!(start_entry("start:2"), Some(2));
        assert_eq!(start_entry("start:x"), None);
        assert_eq!(remove_start_entry("start:1"), None);
        assert_eq!(add_agent_prompt("en").value.as_deref(), Some(""));
        // The machine's prompt has an empty field too, and says what goes in it.
        let machine = connect_machine_prompt("en");
        assert_eq!(machine.value.as_deref(), Some(""));
        assert!(machine
            .message
            .is_some_and(|message| message.contains("user@host")));
        assert_eq!(
            bar_command("connect-machine"),
            Some(BarCommand::ConnectMachine)
        );
        // The question names the program and shows the command whole.
        let asked = start_command_prompt("aider", "aider --model local", "en");
        assert_eq!(asked.title, "Start aider?");
        assert!(asked
            .message
            .is_some_and(|message| message.contains("“aider --model local”")));
        assert!(!asked.destructive);
    }

    #[test]
    fn a_folders_menu_starts_a_terminal_inside_it() {
        let folder = File {
            folder: true,
            ..file("Films", None)
        };
        let menu = file_menu(std::slice::from_ref(&folder), Desktop::Mac, "en");
        assert_eq!(
            titles(&menu)[..2],
            ["Open", "New session"],
            "a folder is the tree's, so it has no Open in New Tab"
        );
        assert_eq!(
            folder_command("new-terminal-inside"),
            Some(FolderCommand::NewTerminalInside)
        );
        // A file has no inside, and several folders have no one place to start it.
        let page = file_menu(&[file("a", None)], Desktop::Mac, "en");
        assert!(page.find("new-terminal-inside").is_none());
        let both = file_menu(&[folder.clone(), folder], Desktop::Mac, "en");
        assert!(both.find("new-terminal-inside").is_none());
    }

    #[test]
    fn a_running_terminal_can_be_ended_from_its_menu_and_its_sessions_row() {
        let running = File {
            terminal: true,
            running: true,
            ..file("t", None)
        };
        let menu = file_menu(&[running], Desktop::Mac, "en");
        assert_eq!(
            titles(&menu)[..3],
            ["Open", "Open in New Tab", "End Session"]
        );
        assert_eq!(
            folder_command("end-session"),
            Some(FolderCommand::EndSession)
        );
        let stopped = File {
            terminal: true,
            ..file("t", None)
        };
        let menu = file_menu(&[stopped], Desktop::Mac, "en");
        assert!(menu.find("end-session").is_none(), "nothing runs to end");

        assert_eq!(end_session_entry_of("t"), "end-session:t");
        assert_eq!(end_session_entry("end-session:t"), Some("t"));
        assert_eq!(end_session_entry("session:t"), None);
    }

    #[test]
    fn quitting_asks_first_only_while_sessions_work_or_wait() {
        assert!(quit_prompt(0, "en").is_none());
        let one = quit_prompt(1, "en").expect("asks");
        assert_eq!(one.title, "Quit Northroom?");
        assert_eq!(action_of(&one), "Quit Northroom");
        assert!(one.destructive && one.value.is_none());
        let three = quit_prompt(3, "en").expect("asks");
        assert!(three.message.expect("says").starts_with("3 sessions"));
        assert_eq!(bar_command("quit"), Some(BarCommand::Quit));
    }

    #[test]
    fn ending_a_session_asks_first_only_while_it_works_or_waits() {
        use crate::terminal::activity::Activity;
        assert!(end_session_prompt("Terminal", Activity::Idle, "en").is_none());
        assert!(end_session_prompt("Terminal", Activity::Finished, "en").is_none());
        let working = end_session_prompt("Claude Code", Activity::Working, "en").expect("asks");
        assert_eq!(working.title, "End Claude Code?");
        assert_eq!(action_of(&working), "End Session");
        assert!(working.destructive && working.value.is_none());
        let waiting = end_session_prompt("Claude Code", Activity::NeedsYou, "en").expect("asks");
        assert_ne!(waiting.message, working.message);
    }

    #[test]
    fn only_one_live_page_offers_the_same_widget_action_in_the_tree_and_tab() {
        use crate::columns::WidgetAction;
        for (action, id, words) in [
            (WidgetAction::Pin, "pin-widget", "Pin as Widget"),
            (WidgetAction::Remove, "remove-widget", "Remove Widget"),
        ] {
            let page = File {
                widget: Some(action),
                ..file("one", None)
            };
            let tree = file_menu(std::slice::from_ref(&page), Desktop::Mac, "en");
            let shown = |widget| Some(TabFile { widget });
            let tab = tab_menu(true, false, shown(Some(action)), Desktop::Mac, "en");
            for menu in [tree, tab] {
                assert_eq!(menu.find(id).unwrap().title, words);
                assert!(separators_are_tidy(&menu));
            }
            assert_eq!(folder_command(id), Some(FolderCommand::Widget(action)));
            let many = file_menu(&[page, file("two", None)], Desktop::Mac, "en");
            assert!(many.find(id).is_none());
            let plain = tab_menu(true, true, shown(None), Desktop::Mac, "en");
            assert!(plain.find(id).is_none());
        }
    }

    #[test]
    fn a_tabs_menu_closes_it_and_reopens_the_last_closed() {
        let tab_menu =
            |closable, reopenable| super::tab_menu(closable, reopenable, None, Desktop::Mac, "en");
        let menu = tab_menu(true, false);
        assert_eq!(titles(&menu), ["Close tab", "Reopen closed tab"]);
        assert!(!menu.entries[1].enabled, "nothing closed yet");
        assert_eq!(menu.entries[1].shortcut, REOPEN_CLOSED_TAB_KEYS.text());
        assert!(tab_menu(true, true).entries[1].enabled);
        assert_eq!(menu.min_width, 160.0);
        assert_eq!(
            (menu.entries[0].id.as_str(), menu.entries[0].enabled),
            (CLOSE_TAB_ENTRY, true)
        );
        assert!(!tab_menu(false, false).entries[0].enabled, "no such tab");
    }

    #[test]
    fn a_files_tab_sends_the_file_as_its_row_in_the_tree_does() {
        for (desktop, sends) in [
            (Desktop::Mac, vec!["Copy", "Share…"]),
            (Desktop::Windows, vec!["Copy", "Share…"]),
            (Desktop::Linux, vec!["Copy", "Show in Folder"]),
        ] {
            let tab = tab_menu(true, true, Some(TabFile { widget: None }), desktop, "en");
            let expected = [sends, vec!["-", "Close tab", "Reopen closed tab"]].concat();
            assert_eq!(titles(&tab), expected);
            let row = file_menu(&[file("one", None)], desktop, "en");
            for entry in &tab.entries[..2] {
                let in_tree = row.find(&entry.id).expect("the tree has it");
                assert_eq!(entry.title, in_tree.title, "on {desktop:?}");
            }
            assert!(tab.entries.iter().all(|entry| entry.icon.is_none()));
        }
    }

    #[test]
    fn a_cells_menu_keeps_the_header_row_and_the_last_column() {
        let body = page_table_menu(2, 3, "en");
        assert_eq!(
            titles(&body),
            [
                "Add row below",
                "Add column",
                "-",
                "Delete row",
                "Delete column"
            ]
        );
        assert_eq!(body.entries[2].kind, Kind::Separator);
        let usable: Vec<bool> = body.entries.iter().map(|entry| entry.enabled).collect();
        assert_eq!(usable, [true, true, true, true, true]);
        let destructive: Vec<bool> = body.entries.iter().map(|entry| entry.destructive).collect();
        assert_eq!(destructive, [false, false, false, true, true]);
        assert!(
            !page_table_menu(0, 3, "en").entries[3].enabled,
            "the header row stays"
        );
        assert!(
            !page_table_menu(1, 1, "en").entries[4].enabled,
            "a table keeps one column"
        );
        assert_eq!(
            (body.min_width, body.icon_gap, body.quiet_labels),
            (0.0, 6.0, false)
        );
        for (id, command) in [
            ("add-row", PageTableCommand::AddRow),
            ("add-column", PageTableCommand::AddColumn),
            ("delete-row", PageTableCommand::DeleteRow),
            ("delete-column", PageTableCommand::DeleteColumn),
        ] {
            assert_eq!(page_table_command(id), Some(command));
        }
        assert_eq!(page_table_command("duplicate"), None);
    }

    #[test]
    fn the_words_are_in_the_interface_language() {
        let english = |key: Key| strings::text("en", key);
        let bar = menu_bar(BarState {
            phones: &[],
            stays: None,
            language: "en",
            ..STATE
        });
        assert_eq!(bar[2].entries[0].title, english(key::MENU_UNDO));
        let card = card_menu(&file("sky", None), Desktop::Mac, "en");
        assert_eq!(
            ["duplicate", "compress", "copy", "share", "reveal"].map(|id| card
                .find(id)
                .expect(id)
                .title
                .clone()),
            ["Duplicate", "Compress", "Copy", "Share…", "Show in Finder"],
            "the drive's new entries in Finder's own words"
        );
        assert_eq!(
            action_of(&rename_prompt("Notes", "en")),
            english(key::COMMON_SAVE)
        );
        assert_eq!(update_failed("en"), "Couldn’t update the file");
        assert_eq!(add_failed("en"), "Couldn’t add the files");
        assert_eq!(import_button("en"), "Import");
    }
}
