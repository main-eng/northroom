//! The FFI for menus, dialogs and their keys (ADR-0001): every menu as JSON (`menus::Menu`),
//! what choosing an entry does (`nr_menu_run` does the core's part and returns the shell's),
//! the dialogs a menu opens (`nr_prompt`), and keys in drawn menus (`menus::keys`) and dialogs
//! (`dialog::keys`). Returned text is borrowed UTF-8,
//! valid until the next call here that returns the same kind of text.

use crate::columns::{Columns, WebAsk};
use crate::dialog::keys::{Dialog, Focus};
use crate::ffi::{text_of, watch_open_columns, with_columns, NrKey, NrKeyPress, NrRect, NrText};
use crate::menus::{self, shortcuts, BarCommand, FolderCommand, Prompt};
use crate::sessions::start::{self, Choice};
use crate::strings::{self, key};
use crate::window::text_size::{self, Step};
use crate::workspace::{DriveError, DriveResult, Entry, EntryKind};
use crate::Relock;
use std::collections::VecDeque;
use std::ffi::c_char;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

fn lend(text: String) -> NrText {
    static LENT: Mutex<String> = Mutex::new(String::new());
    NrText::lend_into(&LENT, text)
}

/// The interface language for every menu and dialog here.
fn language() -> &'static str {
    crate::ffi::interface_language()
}

// MARK: Effects

/// What the shell must do after choosing an entry, answering a dialog or dropping files, once
/// the core has done its part.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Effect {
    Nothing,
    /// Redraw the view from core state.
    Changed,
    /// Reread the open folders from disk.
    Refresh,
    CheckForUpdates,
    /// Open the system folder picker to choose another drive (`nr_selection_choose`).
    ChooseDrive,
    OpenDiagnosticLogs,
    /// Open this file in the system's own app for it.
    OpenWithSystem(PathBuf),
    OpenAddress(String),
    TogglePalette,
    ShowWindow,
    /// Redraw and show a notice explaining what went wrong.
    Toast(&'static str, String),
    /// Open the file the menu was opened on.
    Open,
    /// Rename the file with this id, inline where the view supports it, else via
    /// `nr_prompt_rename`.
    Rename(String),
    /// Name the page just made in its own title, which its tab shows (`ffi::page_name`).
    NamePage,
    /// A dialog is ready (`nr_prompt`).
    Prompt,
    /// Open the platform's open panel to pick files to copy into the folder, with this button
    /// label.
    Import(&'static str),
    /// Keep the dialog open, since a name is required.
    Stays,
    /// The open page handled the choice; the shell's part is in `ffi::page_menu_answer`.
    Page,
    /// Copy these files to the clipboard, as files and as path text.
    CopyFiles(Vec<PathBuf>),
    /// Open the share sheet for these files.
    Share(Vec<PathBuf>),
    /// Show these files in the system file manager.
    Reveal(Vec<PathBuf>),
    /// Have the system do this with the selected words.
    SendWords(menus::text::Send),
    /// Copy the clipboard's files into the drive (`nr_drive_paste`).
    Paste,
    /// The app quits.
    Quit,
}

/// The shell's remaining work after choosing an entry, answering a dialog or dropping files
/// (`NrMenuEffect::effect`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrEffect {
    Nothing,
    /// Redraw.
    Changed,
    /// Reread the folders.
    Refresh,
    CheckForUpdates,
    /// Ask the system folder picker for another drive and pass it to `nr_selection_choose`.
    ChooseDrive,
    /// Open the diagnostic logs' folder.
    OpenDiagnosticLogs,
    /// Open the file `text` in the system's own app for it.
    OpenWithSystem,
    /// Open the URL `text`.
    OpenAddress,
    /// Toggle the command palette.
    TogglePalette,
    ShowWindow,
    /// Redraw and show the notice `text` with `detail` under it.
    Toast,
    /// Open the file the menu was opened on.
    Open,
    /// Rename the file `text`.
    Rename,
    /// Start typing in the open page's title (`ffi::page_name`).
    NamePage,
    /// Show the dialog `nr_prompt` describes.
    Prompt,
    /// Show the open panel with button label `text`.
    ImportFiles,
    /// The dialog stays open.
    Stays,
    /// The open page handled the choice (`ffi::page_menu_answer`).
    Page,
    /// Copy the files `text` (newline-joined absolute paths) to the clipboard, as files and as
    /// path text.
    CopyFiles,
    /// Open the share sheet for the files `text`, anchored where the menu was opened.
    Share,
    /// Show the files `text` in the system file manager.
    Reveal,
    /// Have the system do `text` (`menus::text::Send::of`) with the words selected in the view
    /// that has the keys.
    SendWords,
    /// Read the clipboard's files and copy them in with `nr_drive_paste`.
    Paste,
    /// The app quits.
    Quit,
}

/// An effect for the FFI: the remaining action (`NrEffect`) and its text.
#[repr(C)]
pub struct NrMenuEffect {
    pub effect: NrEffect,
    pub text: NrText,
    pub detail: NrText,
}

fn hand_over(effect: Effect) -> NrMenuEffect {
    static WORDS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
    let (number, text, detail) = match effect {
        Effect::Nothing => (NrEffect::Nothing, String::new(), String::new()),
        Effect::Changed => (NrEffect::Changed, String::new(), String::new()),
        Effect::Refresh => (NrEffect::Refresh, String::new(), String::new()),
        Effect::CheckForUpdates => (NrEffect::CheckForUpdates, String::new(), String::new()),
        Effect::ChooseDrive => (NrEffect::ChooseDrive, String::new(), String::new()),
        Effect::OpenDiagnosticLogs => (NrEffect::OpenDiagnosticLogs, String::new(), String::new()),
        Effect::OpenWithSystem(path) => (
            NrEffect::OpenWithSystem,
            path.to_string_lossy().into_owned(),
            String::new(),
        ),
        Effect::OpenAddress(address) => (NrEffect::OpenAddress, address, String::new()),
        Effect::TogglePalette => (NrEffect::TogglePalette, String::new(), String::new()),
        Effect::ShowWindow => (NrEffect::ShowWindow, String::new(), String::new()),
        Effect::Toast(title, detail) => (NrEffect::Toast, title.to_owned(), detail),
        Effect::Open => (NrEffect::Open, String::new(), String::new()),
        Effect::Rename(id) => (NrEffect::Rename, id, String::new()),
        Effect::NamePage => (NrEffect::NamePage, String::new(), String::new()),
        Effect::Prompt => (NrEffect::Prompt, String::new(), String::new()),
        Effect::Import(button) => (NrEffect::ImportFiles, button.to_owned(), String::new()),
        Effect::Stays => (NrEffect::Stays, String::new(), String::new()),
        Effect::Page => (NrEffect::Page, String::new(), String::new()),
        Effect::CopyFiles(paths) => (NrEffect::CopyFiles, joined(&paths), String::new()),
        Effect::Share(paths) => (NrEffect::Share, joined(&paths), String::new()),
        Effect::Reveal(paths) => (NrEffect::Reveal, joined(&paths), String::new()),
        Effect::SendWords(send) => (NrEffect::SendWords, send.id().to_owned(), String::new()),
        Effect::Paste => (NrEffect::Paste, String::new(), String::new()),
        Effect::Quit => (NrEffect::Quit, String::new(), String::new()),
    };
    let mut words = WORDS.relock();
    *words = (text, detail);
    NrMenuEffect {
        effect: number,
        text: NrText::borrowing(&words.0),
        detail: NrText::borrowing(&words.1),
    }
}

/// Paths as the shell receives them: absolute, one per line.
fn joined(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The effect of making a page or a folder: a person names it at once, as `naming` its id says,
/// or a notice says why the drive refused it.
fn made(outcome: Option<DriveResult<String>>, naming: impl FnOnce(String) -> Effect) -> Effect {
    watch_open_columns();
    match outcome {
        Some(Err(error)) => Effect::Toast(menus::update_failed(language()), error.say(language())),
        Some(Ok(id)) => naming(id),
        None => Effect::Changed,
    }
}

/// The effect of a drive change: a redraw, or a notice of why the drive refused it.
fn changed(outcome: Option<DriveResult<()>>) -> Effect {
    watch_open_columns();
    match outcome {
        Some(Err(error)) => Effect::Toast(menus::update_failed(language()), error.say(language())),
        _ => Effect::Changed,
    }
}

// MARK: The menu bar and the tray

/// A core menu, as the shell names it when requesting it and when an entry is chosen
/// (`nr_menu_run`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMenu {
    /// The menu bar.
    Bar,
    Tray,
    /// A row's menu in the tree (`menu_folder`).
    File,
    /// The menu of the tree's empty space (`menu_folder`).
    Background,
    /// A page block's menu (`menu_page_block`).
    PageBlock,
    /// A table cell's menu (`menu_page_table`).
    PageTable,
    /// A tab's menu (`menu_tab`).
    Tab,
    /// The sessions list's entries (`sessions::list`), and the menu of its rows
    /// (`menu_listed_sessions`).
    Sessions,
    /// The new-session menu, of the sessions list's first row (`menu_start_session`).
    StartSession,
    /// A pinned page's menu (`menu_widget`).
    Widget,
    /// The menu of the computers, at the sidebar's foot (`menu_computers`).
    Computers,
    /// The app's menu, at the sidebar's foot (`menu_app`), of the menu bar's entries.
    App,
}

/// Whether the window shows a drive, and not Settings in its place.
pub(crate) fn folder_shows() -> bool {
    with_columns(|_| ()).is_some() && crate::ffi::nr_settings_tab() < 0
}

fn bar_state<'a>(
    update_label: &'a str,
    phones: &'a [crate::remote::app::Paired],
) -> menus::BarState<'a> {
    let links = crate::rules::allow_links();
    let reached = links && crate::remote::app::is_connected_to() && crate::remote::stay::can();
    menus::BarState {
        phones,
        links,
        stays: reached.then(crate::remote::stay::is_on),
        update_label,
        update_enabled: crate::update::ffi::menu_enabled(),
        folder_shows: folder_shows(),
        drive_changeable: crate::paths::get().fixed_drive.is_none(),
        sidebar_hidden: with_columns(|columns| columns.sidebar_hidden()).unwrap_or(false),
        widgets_hidden: with_columns(|columns| columns.widgets_hidden()).flatten(),
        widgets_edited: with_columns(|columns| columns.widgets_edited()).unwrap_or(false),
        open_widget: with_columns(|columns| columns.open_widget_action()).flatten(),
        shown_as_text: crate::ffi::opened_as_text(),
        text_is_details: crate::ffi::opened_names_details(),
        turns: crate::ffi::opened_turns().is_some(),
        web: crate::web::ffi::web_showing().then(|| crate::web::ffi::web_address().is_some()),
        locates: crate::web::ffi::web_locates(),
        files: menus::BarFiles::default(),
        sends: *SENDS.relock(),
        desktop: menus::Desktop::this(),
        language: language(),
    }
}

/// What this computer's system does with selected words, as the shell found it (`system_sends`).
static SENDS: Mutex<menus::text::Sends> = Mutex::new(menus::text::Sends {
    looks_up: false,
    translates: false,
    shares: false,
});

/// The system does `sends` with selected words, which a text's menu and the Edit menu offer from
/// now on. None until this is called.
pub fn system_sends(sends: menus::text::Sends) {
    *SENDS.relock() = sends;
}

/// What the tree has selected, for the menu bar's File menu: how many files, and of one alone
/// whether it is a folder and the icons it can be given.
fn bar_selection() -> (usize, bool, Option<crate::settings::icons::Choice>) {
    with_columns(|columns| {
        let ids = columns.selected_ids();
        let one = match &ids[..] {
            [id] => columns.entries_of(std::slice::from_ref(id)).pop(),
            _ => None,
        };
        let folder = one.as_ref().is_some_and(|entry| entry.kind.holds_files());
        let icons = one.and_then(|entry| columns.workspace().icon_choice(&entry.id, folder));
        (ids.len(), folder, icons)
    })
    .unwrap_or_default()
}

fn update_label() -> String {
    crate::update::ffi::menu_label().to_owned()
}

/// The menu bar's menus, with the keys the person set.
pub fn menu_bar() -> Vec<menus::Menu> {
    keyed_bar().0
}

/// The menu bar's menus, and the keys of the settings file they can't have.
fn keyed_bar() -> (Vec<menus::Menu>, Vec<shortcuts::Refused>) {
    let mut bar = bar_as_it_comes();
    let refused = shortcuts::set().give(&mut bar);
    (bar, refused)
}

fn bar_as_it_comes() -> Vec<menus::Menu> {
    let label = update_label();
    let phones = crate::remote::app::devices();
    let (count, folder, icons) = bar_selection();
    menus::menu_bar(menus::BarState {
        files: menus::BarFiles {
            count,
            folder,
            icons: icons.as_ref(),
        },
        ..bar_state(&label, &phones)
    })
}

/// The tray's menu.
pub fn menu_tray() -> menus::Menu {
    menus::tray(
        &update_label(),
        crate::update::ffi::menu_enabled(),
        &crate::sessions::ffi::running_now(),
        language(),
    )
    .keyed_as(&menu_bar())
}

/// The app's menu, at the sidebar's foot (`menus::app`).
pub fn menu_app() -> menus::Menu {
    menus::app::menu(menu_bar())
}

/// Takes the keys the settings `file` gives the app's commands into use, and shows a notice of any
/// that can't be used. Returns whether they changed.
pub(crate) fn load_shortcuts(file: &Path) -> Result<bool, String> {
    let changed = shortcuts::load(file)?;
    let refused = if changed { keyed_bar().1 } else { Vec::new() };
    if !refused.is_empty() {
        let why: Vec<String> = refused.iter().map(|one| one.say(language())).collect();
        let title = crate::strings::text(language(), key::SHORTCUTS_REFUSED);
        leave_notice(title, why.join(" "));
    }
    Ok(changed)
}

/// The keys of every command as they are now, by what the settings file calls it, and what is
/// wrong with the ones it gives, for an agent that is to change them.
pub(crate) fn shortcuts_now() -> (serde_json::Map<String, serde_json::Value>, Vec<String>) {
    let refused = keyed_bar().1;
    let wrong = refused.iter().map(|one| one.say(language())).collect();
    let held = shortcuts::set().held(&mut bar_as_it_comes());
    (held.now(), wrong)
}

/// The command whose keys Settings ▸ Shortcuts asks for.
static ASKING: Mutex<Option<shortcuts::page::Asking>> = Mutex::new(None);

fn shortcuts_sheet() -> shortcuts::page::Sheet<'static> {
    let mut computers: Vec<String> = crate::remote::app::computers()
        .into_iter()
        .map(|computer| computer.name)
        .collect();
    // This one alone is no choice.
    if !computers.is_empty() {
        computers.insert(0, crate::remote::run::computer_name());
    }
    let mut bar = bar_as_it_comes();
    shortcuts::page::Sheet::of(shortcuts::set(), &mut bar, &computers, language())
}

/// Settings ▸ Shortcuts (`shortcuts::page`).
pub(crate) fn shortcuts_page() -> crate::settings::page::Page {
    shortcuts_sheet().page(ASKING.relock().as_ref())
}

/// Handles use of a control of Settings ▸ Shortcuts, and writes the keys that changes into the
/// settings file. They are in use at once; a file that can't be written keeps the ones before.
pub(crate) fn shortcuts_act(action: &str, value: &str) {
    let file = crate::paths::get().settings_file;
    // The watch on the file may not have told of an agent's change yet, which is not written
    // over. A file that does not read says why when it is written.
    let _ = load_shortcuts(&file);
    let changed = shortcuts_sheet().act(&mut ASKING.relock(), action, value);
    let Some(keys) = changed else {
        return;
    };
    let kept = crate::settings::file::write(&file, shortcuts::KEYS, keys.said())
        .map_err(|why| why.to_string())
        .and_then(|()| load_shortcuts(&file));
    if let Err(why) = kept {
        leave_notice(menus::update_failed(language()), why);
    }
}

/// The tooltip on the menu bar's Northroom icon.
#[no_mangle]
pub extern "C" fn nr_menu_tray_tooltip() -> NrText {
    NrText::borrowing(menus::TRAY_TOOLTIP)
}

fn run_bar(command: BarCommand) -> Effect {
    use crate::ffi::{
        nr_history_back, nr_history_forward, nr_home_open, nr_settings_open, nr_tab_closable,
        nr_tab_close, nr_tab_reopen_closed, nr_tabs_active, nr_tabs_count, toggle_hidden_files,
    };
    match command {
        BarCommand::CheckForUpdates => Effect::CheckForUpdates,
        BarCommand::ShowSettings => {
            nr_settings_open();
            Effect::Changed
        }
        BarCommand::ShowShortcuts => {
            crate::settings::page::show(crate::settings::page::TAB_SHORTCUTS);
            nr_settings_open();
            Effect::Changed
        }
        BarCommand::ChooseDrive => Effect::ChooseDrive,
        BarCommand::ConnectPhone => connect_phone(),
        BarCommand::ConnectMachine => connect_machine(),
        BarCommand::ForgetPhone(key) => ask_to_forget_phone(key),
        BarCommand::ToggleStay => closed().unwrap_or_else(toggle_stay),
        BarCommand::ToggleSidebar => {
            crate::window::ffi::toggle_sidebar();
            Effect::Changed
        }
        BarCommand::ToggleWidgets => {
            with_columns(Columns::toggle_widgets);
            Effect::Changed
        }
        BarCommand::EditWidgets => {
            with_columns(|columns| columns.edit_widgets(!columns.widgets_edited()));
            Effect::Changed
        }
        BarCommand::Widget(action) => {
            with_columns(|columns| columns.change_open_widget(action));
            Effect::Changed
        }
        BarCommand::ToggleSource => {
            if crate::ffi::toggle_as_text() {
                Effect::Changed
            } else {
                Effect::Nothing
            }
        }
        BarCommand::Turn { clockwise } => {
            if crate::ffi::turn_opened(clockwise) {
                Effect::Refresh
            } else {
                Effect::Nothing
            }
        }
        BarCommand::Reload if web_asked(WebAsk::Reload) => Effect::Changed,
        BarCommand::Reload => Effect::Refresh,
        BarCommand::ToggleHiddenFiles => {
            toggle_hidden_files();
            Effect::Changed
        }
        BarCommand::TogglePalette => Effect::TogglePalette,
        BarCommand::Home => {
            nr_home_open();
            Effect::Changed
        }
        BarCommand::StartTerminal => start_terminal(),
        BarCommand::File(command) => run_file(command),
        BarCommand::CloseTab if nr_tab_closable(nr_tabs_active()) => {
            nr_tab_close(nr_tabs_active());
            Effect::Changed
        }
        // On Home there is no tab in use to close.
        BarCommand::CloseTab if nr_tabs_count() > 0 => Effect::Nothing,
        // With no tab left it closes the window, which quits.
        BarCommand::CloseTab | BarCommand::Quit => quit_or_ask(),
        BarCommand::ReopenClosedTab => {
            nr_tab_reopen_closed();
            Effect::Changed
        }
        BarCommand::Back => {
            nr_history_back();
            Effect::Changed
        }
        BarCommand::Forward => {
            nr_history_forward();
            Effect::Changed
        }
        BarCommand::OpenDiagnosticLogs => Effect::OpenDiagnosticLogs,
        BarCommand::OpenAcknowledgements => Effect::OpenWithSystem(crate::acknowledgements::file()),
        BarCommand::OpenHelp => Effect::OpenAddress(menus::HELP_ADDRESS.to_owned()),
        BarCommand::ShowWindow => Effect::ShowWindow,
        BarCommand::ShowNextSession => show_next_session(),
        BarCommand::OpenLocation => {
            crate::web::ffi::web_open_location();
            Effect::Changed
        }
        BarCommand::FindInPage => web_effect(WebAsk::Find),
        BarCommand::Zoom(step) if web_asked(WebAsk::Zoom(step)) => Effect::Changed,
        BarCommand::Zoom(step) => zoom_app(step),
        BarCommand::OpenInBrowser => {
            crate::web::ffi::web_address().map_or(Effect::Nothing, Effect::OpenAddress)
        }
        BarCommand::Send(send) => Effect::SendWords(send),
    }
}

/// Draws the app a step larger or smaller, or at its own size, and says so when the window has no
/// room for more.
fn zoom_app(step: Step) -> Effect {
    match text_size::reached(step) {
        Some(size) => {
            crate::ffi::change_appearance(|settings| settings.set_text_size(size));
            Effect::Changed
        }
        None if step == Step::Closer && text_size::shown() < text_size::LARGEST => Effect::Toast(
            strings::text(language(), key::TEXT_SIZE_NO_ROOM),
            strings::text(language(), key::TEXT_SIZE_NO_ROOM_DETAIL).to_owned(),
        ),
        None => Effect::Nothing,
    }
}

/// Asks the web page the active tab shows to carry out `ask` (ADR-0028). False when the tab
/// shows none.
fn web_asked(ask: WebAsk) -> bool {
    crate::web::ffi::web_ask(ask)
}

/// The effect of asking the web page the active tab shows to carry out `ask`.
fn web_effect(ask: WebAsk) -> Effect {
    if web_asked(ask) {
        Effect::Changed
    } else {
        Effect::Nothing
    }
}

// MARK: The sessions' menu

/// Starts a session in the folder on screen (`Columns::worked_in`) with what was started last.
/// Nothing happens before a drive is open.
fn start_terminal() -> Effect {
    start_in(|columns| columns.worked_in(), last_started().as_deref())
}

/// The command the person started last (ADR-0005). One who has started nothing gets their shell.
fn last_started() -> Option<String> {
    crate::ffi::agent_started_last()
}

/// Starts a session that runs `command` (`ffi::run_at_start`; `None` for the person's shell alone)
/// in the `folder` it is given of the drive shown, on the computer whose drive that is.
fn start_in(
    folder: impl FnOnce(&mut Columns) -> crate::workspace::Location,
    command: Option<&str>,
) -> Effect {
    let started = with_columns(|columns| {
        let folder = folder(columns);
        match columns.starts_there(&folder) {
            Some(there) => Ok(Err(there)),
            None => columns.start_terminal_in(&folder, language()).map(Ok),
        }
    });
    match started {
        Some(Ok(Err((key, folder)))) => {
            let there = command.zip(crate::remote::app::starts(&key));
            let runs = there.map(|(command, there)| there.runs(command));
            let command = runs.unwrap_or_else(|| command.map(str::to_owned));
            // It opens here once that computer says which it is.
            match crate::remote::app::start(&key, &folder, command.as_deref()) {
                Some(_) => changed(None),
                None => changed(Some(Err(DriveError::Failed(away(&key))))),
            }
        }
        Some(Ok(Ok(id))) => {
            if let Some(command) = command {
                crate::ffi::run_at_start(&id, command);
            }
            changed(None)
        }
        Some(Err(refused)) => changed(Some(Err(refused))),
        None => changed(None),
    }
}

/// That the computer with `key` can't be asked anything now.
fn away(key: &str) -> String {
    let computers = crate::remote::app::computers().into_iter();
    let name = computers.filter(|computer| computer.key == key);
    let name = name.map(|computer| computer.name).next();
    crate::strings::text(language(), crate::strings::key::COMPUTER_AWAY)
        .replace("{name}", &name.unwrap_or_default())
}

// MARK: What a new session starts with

/// The rows of the new-session menu as last built (`menu_start_session`), which its
/// entries name by place.
static START_MENU: Mutex<Vec<Choice>> = Mutex::new(Vec::new());

/// What a new session can start with now (`start::choices`): the known agents installed and
/// not taken off the menu, the person's own commands from the settings file as it stands, and
/// a plain terminal. A settings file that does not read lists none of the person's own. While the
/// window shows another computer's drive, it is what that one can start (`starts`).
pub(crate) fn start_choices() -> Vec<Choice> {
    let there = crate::sessions::starts::shown();
    there.map_or_else(own_choices, |there| there.choices(language()))
}

/// As `start_choices`, of this computer whatever the window shows.
pub(crate) fn own_choices() -> Vec<Choice> {
    let settings =
        crate::settings::file::read(&crate::paths::get().settings_file).unwrap_or_default();
    let listed = start::Listed::read(&settings);
    let found = crate::app().found_agents.relock().clone();
    // Nothing is known to be missing until they were looked for.
    let offered = found.map_or_else(Vec::new, |found| {
        let fetches = crate::sessions::bridge::program().is_some();
        start::or_picked_from(found.installed, &listed, fetches)
    });
    let terminal = crate::strings::text(language(), crate::strings::key::TERMINAL_SHELL_LABEL);
    start::choices(&offered, &listed, terminal)
}

/// The new-session menu (`menus::start_menu`), the row a plain press starts ticked.
pub fn menu_start_session() -> menus::Menu {
    let choices = start_choices();
    let default = start::default_of(&choices, crate::ffi::agent_started_last().as_deref());
    let list = match crate::places::shown() {
        None => menus::StartList::ThisComputers,
        Some(_) => menus::StartList::AnotherComputers,
    };
    let menu = menus::start_menu(&choices, default, list, language());
    *START_MENU.relock() = choices;
    menu
}

/// Whether a press on the sessions list's first row asks what to start: nothing has been started
/// yet, so there is nothing to start again. It then opens its menu in place of a session.
#[no_mangle]
pub extern "C" fn nr_start_session_asks() -> bool {
    crate::ffi::agent_started_last().is_none()
}

/// Starts a session with row `at` of the new-session menu. A command from the
/// settings file that has not run before is asked about first (`start::Approved`).
fn run_start(at: usize) -> Effect {
    let Some(choice) = START_MENU.relock().get(at).cloned() else {
        return Effect::Nothing;
    };
    if start::Approved::read(&crate::paths::get().support).lets_run(&choice) {
        start_with(&choice)
    } else {
        let prompt = menus::start_command_prompt(
            start::program_of(&choice.command),
            &choice.command,
            language(),
        );
        ask(Ask::StartCommand(choice), prompt)
    }
}

/// Runs entry `id` of the new-session menu: a row starts its session, a row's X takes
/// it off the menu, and Add Agent asks for a command.
fn run_start_menu(id: &str) -> Effect {
    if id == menus::ADD_AGENT_ENTRY {
        return ask(Ask::AddAgent, menus::add_agent_prompt(language()));
    }
    if let Some(at) = menus::remove_start_entry(id) {
        let Some(choice) = START_MENU.relock().get(at).cloned() else {
            return Effect::Nothing;
        };
        return write_agents(|listed| Some(listed.removed(&choice.command)));
    }
    menus::start_entry(id).map_or(Effect::Nothing, run_start)
}

/// Adds a row to the new-session menu that runs `command`, typed by the person, so it runs
/// without asking (`start::Approved`).
fn add_agent(command: &str) -> Effect {
    write_agents(|listed| {
        let (listed, kept) = listed.added(command)?;
        let support = crate::paths::get().support;
        if let Err(error) = start::Approved::read(&support).approve(&support, &kept) {
            eprintln!("the added command was not kept as approved, and asks once: {error}");
        }
        Some(listed)
    })
}

/// Writes the settings file's `agents` and `agents_hidden` keys as `change` makes them from
/// what it lists now (`start::Listed`). A file that does not read is left alone for whoever
/// broke it (`settings::file`).
fn write_agents(change: impl FnOnce(start::Listed) -> Option<start::Listed>) -> Effect {
    let file = crate::paths::get().settings_file;
    let Ok(settings) = crate::settings::file::read(&file) else {
        return Effect::Nothing;
    };
    let Some(listed) = change(start::Listed::read(&settings)) else {
        return Effect::Nothing;
    };
    if let Err(error) = crate::settings::file::write_keys(&file, listed.values()) {
        eprintln!("the agents were not written to the settings file: {error}");
    }
    Effect::Nothing
}

/// Starts a session in the folder on screen with `choice`, which the next plain press then
/// starts again. A plain terminal runs nothing and changes nothing about the next press.
fn start_with(choice: &Choice) -> Effect {
    let command = (!choice.command.is_empty()).then_some(choice.command.as_str());
    if let Some(command) = command {
        crate::terminal::resume::chose(command);
    }
    start_in(|columns| columns.worked_in(), command)
}

/// Approves `choice`'s command, once the person said to start it, and starts it.
fn approve_and_start(choice: &Choice) -> Effect {
    let support = crate::paths::get().support;
    let mut approved = start::Approved::read(&support);
    if let Err(error) = approved.approve(&support, &choice.command) {
        eprintln!("the approved command was not kept, and asks again next time: {error}");
    }
    start_with(choice)
}

/// The right click menu of the rows `ids` selected together in the sessions list
/// (`menus::listed_sessions_menu`); its entries run as the sessions menu's.
pub fn menu_listed_sessions(ids: &[String]) -> menus::Menu {
    menus::listed_sessions_menu(ids, language())
}

/// Runs sessions menu entry `id` when it is of a sessions list row menu: Open in New Tab
/// (`menus::session_tab_entry`) shows that session in a tab of its own, and End N Sessions
/// (`menus::end_sessions_entry`) ends them. `None` for any other entry.
fn run_listed(id: &str) -> Option<Effect> {
    if let Some(file) = menus::session_tab_entry(id) {
        crate::places::go_to_in_tab(file);
        return Some(changed(None));
    }
    menus::end_sessions_entry(id).map(|files| end_sessions_or_ask(&files))
}

/// Ends the sessions of terminal files `ids` together, asking once first while any of them is
/// working or waiting (`menus::end_sessions_prompt`).
fn end_sessions_or_ask(ids: &[&str]) -> Effect {
    use crate::terminal::activity::Activity;
    let ids: Vec<String> = ids
        .iter()
        .filter(|id| crate::ffi::session_activity(id).is_some())
        .map(|id| (*id).to_owned())
        .collect();
    let busy = ids.iter().any(|id| {
        matches!(
            crate::ffi::session_activity(id),
            Some(Activity::Working | Activity::NeedsYou)
        )
    });
    match menus::end_sessions_prompt(ids.len(), busy, language()) {
        Some(prompt) => ask(Ask::EndSessions(ids), prompt),
        None => {
            for id in &ids {
                crate::ffi::end_session(id);
            }
            changed(None)
        }
    }
}

// MARK: The computers

/// Whether a session of this computer needs the person.
fn this_needs() -> bool {
    use crate::terminal::activity::Activity;
    let running = crate::sessions::ffi::running_for_devices();
    running.iter().any(|one| one.activity == Activity::NeedsYou)
}

/// The menu of the computers, at the sidebar's foot (`menus::computers`); empty with no other
/// computer to go to.
pub fn menu_computers() -> menus::Menu {
    let this = crate::remote::run::computer_name();
    let shown = crate::places::shown();
    let computers = crate::remote::app::computers();
    menus::computers::menu(
        (&this, this_needs()),
        &computers,
        shown.as_deref(),
        language(),
    )
}

/// What the sidebar's foot says: the computer whose drive the window shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputerShown {
    /// Its name, and after it what stands in the way of it (`computers::title`), which starts
    /// at byte `stands`.
    pub title: String,
    pub stands: usize,
    /// There is another computer to go to.
    pub others: bool,
    /// A session needs the person on a computer that is not shown.
    pub needs_you: bool,
}

pub fn computer_shown() -> ComputerShown {
    let computers = crate::remote::app::computers();
    let shown = crate::places::shown();
    let is_shown = |computer: &&crate::remote::reach::Seen| Some(&computer.key) == shown.as_ref();
    let mut others = computers.iter().filter(|computer| !is_shown(computer));
    let needs_you = others.any(menus::computers::needs) || (shown.is_some() && this_needs());
    let (title, stands) = match computers.iter().find(is_shown) {
        Some(one) => (menus::computers::title(one, language()), one.name.len()),
        None => {
            let name = crate::remote::run::computer_name();
            let stands = name.len();
            (name, stands)
        }
    };
    ComputerShown {
        title,
        stands,
        others: !computers.is_empty(),
        needs_you,
    }
}

/// Shows the drive of the computer with `key`, or this one's.
fn show_computer(key: Option<&str>) -> Effect {
    if crate::places::show(key) {
        return Effect::Changed;
    }
    let words = away(key.unwrap_or_default());
    changed(Some(Err(DriveError::Failed(words))))
}

/// Shows the computer at `place` in the computers' menu; a key past the last does nothing.
fn show_computer_at(place: usize) -> Effect {
    let computers = crate::remote::app::computers();
    match place.checked_sub(1) {
        None => show_computer(None),
        Some(at) => computers.get(at).map_or(Effect::Nothing, |computer| {
            show_computer(Some(&computer.key))
        }),
    }
}

/// Shows terminal file `id`'s session (`Columns::show_session`).
fn show_session(id: &str) -> Effect {
    crate::places::go_to(id);
    changed(None)
}

/// Shows a session chosen from outside the window (the menu bar icon, a notification). The
/// window is told to redraw, since nothing in it was pressed, and comes to the front.
fn show_session_in_front(id: &str) -> Effect {
    match show_session(id) {
        Effect::Changed => {
            crate::notify_changed();
            Effect::ShowWindow
        }
        refused => refused,
    }
}

/// Goes to the next session waiting for the person (`sessions::next`), starting after the one
/// in the active tab; does nothing when none is waiting.
fn show_next_session() -> Effect {
    let shown = with_columns(|columns| {
        columns
            .tab_terminal(columns.active_tab()?)
            .map(|opened| opened.id.clone())
    })
    .flatten();
    let running = crate::sessions::ffi::running_now();
    match crate::sessions::next(&running, shown.as_deref()) {
        Some(session) => show_session(&session.id),
        None => Effect::Nothing,
    }
}

/// Runs a command palette command (`nr_palette_key`'s `run`), with the same effect as its menu
/// item, which it may be itself (`commands::menu_commands`). A running session's command shows that
/// session, as its row in the sessions list does, and a file's or folder's opens it (`open_found`).
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_palette_run(id: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    hand_over(if let Some(session) = menus::session_entry(&id) {
        show_session(session)
    } else if let Some(path) = crate::commands::file_of(&id) {
        open_found(path)
    } else if let Some(address) = crate::commands::web_of(&id) {
        crate::web::ffi::web_open(address, crate::columns::Opening::Front);
        Effect::Changed
    } else if let Some(item) = crate::commands::menu_item_of(&id) {
        run_menu_item(&id, item)
    } else {
        menus::palette_command(&id).map_or(Effect::Nothing, run_bar)
    })
}

/// Runs the menu bar's `item` for the palette's command `id`, unless the menu would not take it by
/// now: a session may have ended, or a device gone, while the palette was open.
fn run_menu_item(id: &str, item: &str) -> Effect {
    let offered = crate::commands::menu_commands(&menu_bar());
    match menus::bar_command(item) {
        Some(command) if offered.iter().any(|now| now.id == id) => run_bar(command),
        _ => Effect::Nothing,
    }
}

/// Opens a file or folder the palette found (`commands::Files`) as a path another program asks
/// for (`Columns::open_from_outside`): a file in its tab, or a new one, and a folder open and
/// selected in the tree. A file gone since the drive was walked says why it did not open.
fn open_found(path: &std::path::Path) -> Effect {
    crate::remote::app::place(path);
    let opened =
        with_columns(|columns| columns.open_from_outside(path, crate::columns::Opening::Front));
    changed(opened)
}

// MARK: A folder's menus

/// What the currently open folder menu targets.
struct FolderMenu {
    which: NrMenu,
    clicked: String,
    group: Vec<String>,
}

impl FolderMenu {
    /// The menu of `file` alone.
    fn of_file(file: String) -> Self {
        Self {
            which: NrMenu::File,
            clicked: file.clone(),
            group: vec![file],
        }
    }
}

static FOLDER_MENU: Mutex<Option<FolderMenu>> = Mutex::new(None);

fn menu_file(entry: Entry) -> menus::File {
    let beside = beside(&entry);
    menus::File {
        widget: with_columns(|columns| columns.widget_action(&entry.id)).flatten(),
        icons: with_columns(|columns| {
            columns
                .workspace()
                .icon_choice(&entry.id, entry.kind.holds_files())
        })
        .flatten(),
        beside,
        terminal: entry.kind == EntryKind::Terminal,
        running: entry.kind == EntryKind::Terminal
            && crate::ffi::session_activity(&entry.id).is_some(),
        folder: entry.kind.holds_files() && entry.protection.is_none(),
        protection: entry
            .protection
            .map(|protection| crate::strings::text(language(), protection.words())),
        id: entry.id,
        title: entry.title,
    }
}

/// Whether `entry`'s folder accepts a new file beside it, as Compress writes there
/// (`Columns::plan_compress`).
fn beside(entry: &Entry) -> menus::Beside {
    let planned =
        with_columns(|columns| columns.plan_compress(std::slice::from_ref(&entry.id), language()));
    match planned {
        Some(Ok(Some(_))) => menus::Beside::TakesFiles,
        Some(Ok(None) | Err(_)) | None => menus::Beside::Protected,
    }
}

/// The current paths of files `ids`, skipping any that are gone.
fn paths_of(ids: &[String]) -> Vec<PathBuf> {
    with_columns(|columns| {
        ids.iter()
            .filter_map(|id| columns.workspace().path_of(id).ok())
            .collect()
    })
    .unwrap_or_default()
}

/// The `effect` for files `ids`; nothing when none exists.
fn with_paths(ids: &[String], effect: fn(Vec<PathBuf>) -> Effect) -> Effect {
    let paths = paths_of(ids);
    if paths.is_empty() {
        return Effect::Nothing;
    }
    effect(paths)
}

/// Whether the clipboard holds files, as last reported by the shell
/// (`nr_set_clipboard_holds_files`).
static CLIPBOARD_HOLDS_FILES: AtomicBool = AtomicBool::new(false);

/// Sets whether the clipboard holds files. The shell calls this before requesting a folder
/// background menu, whose Paste is enabled only then.
#[no_mangle]
pub extern "C" fn nr_set_clipboard_holds_files(holds: bool) {
    CLIPBOARD_HOLDS_FILES.store(holds, Ordering::Relaxed);
}

fn clipboard() -> menus::Clipboard {
    if CLIPBOARD_HOLDS_FILES.load(Ordering::Relaxed) {
        menus::Clipboard::Files
    } else {
        menus::Clipboard::Other
    }
}

/// The files `ids` as their folders list them, skipping any that are gone.
fn entries(ids: &[String]) -> Vec<Entry> {
    with_columns(|columns| columns.entries_of(ids)).unwrap_or_default()
}

/// A menu of the tree, remembering its target for `nr_menu_run`. `which` is a row's
/// (`clicked`, plus `selected`, the rows selected with it), or the empty space's. Its entries
/// act in the folder the tree's commands act in (`Columns::command_folder`).
pub fn menu_folder(which: NrMenu, clicked: &str, selected: &[String]) -> menus::Menu {
    let group: Vec<String> = match which {
        NrMenu::File => menus::menu_group(clicked, selected)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    let files: Vec<menus::File> = entries(&group).into_iter().map(menu_file).collect();
    let desktop = menus::Desktop::this();
    let menu = match which {
        NrMenu::File if files.is_empty() => menus::Menu::new("", Vec::new()),
        NrMenu::File => menus::file_menu(&files, desktop, language()),
        NrMenu::Background => {
            menus::background_menu(crate::ffi::folder_refusal(), clipboard(), language())
        }
        _ => menus::Menu::new("", Vec::new()),
    };
    *FOLDER_MENU.relock() = Some(FolderMenu {
        which,
        clicked: clicked.to_owned(),
        group,
    });
    menu
}

fn change_icon(id: &str, change: crate::settings::icons::Change) -> Effect {
    match with_columns(|columns| columns.set_icon(id, change, language())) {
        Some(Ok(())) => {
            crate::notify_changed();
            Effect::Changed
        }
        Some(Err(error)) => Effect::Toast(menus::update_failed(language()), error),
        None => Effect::Nothing,
    }
}

fn run_folder(menu: &FolderMenu, command: FolderCommand) -> Effect {
    let group = &menu.group;
    match command {
        FolderCommand::Open => Effect::Open,
        FolderCommand::Widget(action) => {
            with_columns(|columns| columns.change_widget(&menu.clicked, action));
            Effect::Changed
        }
        FolderCommand::EndSession => end_session_or_ask(&menu.clicked),
        FolderCommand::OpenInNewTab => {
            with_columns(|columns| columns.show_in_tab(&menu.clicked));
            changed(None)
        }
        FolderCommand::Icon(change) => change_icon(&menu.clicked, change),
        FolderCommand::Rename => Effect::Rename(menu.clicked.clone()),
        FolderCommand::Duplicate => changed(with_columns(|columns| columns.duplicate(group))),
        FolderCommand::Compress => start_compress(group),
        FolderCommand::Copy => copy_files(group),
        FolderCommand::Share => with_paths(group, |files| once_here(files, Effect::Share)),
        FolderCommand::Reveal => with_paths(group, |files| once_here(files, Effect::Reveal)),
        FolderCommand::Trash => changed(with_columns(|columns| columns.trash(group))),
        FolderCommand::Paste => Effect::Paste,
        // A page shows at once, so it is named where it is read, and written in next. A folder
        // has no place but its row, where Finder's New Folder is named too.
        FolderCommand::NewPage => made(
            with_columns(|columns| columns.create_page(language())),
            |_| Effect::NamePage,
        ),
        FolderCommand::NewFolder => made(
            with_columns(|columns| columns.create_folder(language())),
            Effect::Rename,
        ),
        FolderCommand::NewTerminal => start_in(
            |columns| columns.command_folder(),
            last_started().as_deref(),
        ),
        FolderCommand::NewTerminalInside => {
            let inside = crate::workspace::Location {
                folder_id: Some(menu.clicked.clone()),
            };
            start_in(|_| inside, last_started().as_deref())
        }
        FolderCommand::Import => Effect::Import(menus::import_button(language())),
    }
}

/// Runs tree command `command`, chosen in the menu bar's File menu (`menus::FILE_ENTRY`), on
/// the tree's selected files, as their own menu does. No row was clicked for it, so a new page
/// or folder is made, and files are imported, in the folder a new session starts in
/// (`Columns::act_where_worked`), a rename is of the one file Return renames
/// (`Columns::rename_row`), and a command for one file does nothing while several are
/// selected. What the File menu leaves out does nothing, and nothing does while the tree is
/// out of sight.
fn run_file(command: FolderCommand) -> Effect {
    // Its items are off while the tree is out of sight; a selection nobody sees is not acted on.
    let shows = with_columns(|columns| !columns.sidebar_hidden()).unwrap_or(false);
    if !shows || crate::ffi::nr_settings_tab() >= 0 {
        return Effect::Nothing;
    }
    let group = selected_ids();
    let alone = group.len() == 1;
    let runs = match command {
        FolderCommand::NewPage | FolderCommand::NewFolder | FolderCommand::Import => {
            with_columns(Columns::act_where_worked).is_some()
        }
        FolderCommand::Rename => alone && with_columns(Columns::rename_row).flatten().is_some(),
        FolderCommand::OpenInNewTab | FolderCommand::Icon(_) => alone,
        FolderCommand::Duplicate
        | FolderCommand::Compress
        | FolderCommand::Share
        | FolderCommand::Reveal
        | FolderCommand::Trash => !group.is_empty(),
        FolderCommand::Open
        | FolderCommand::Widget(_)
        | FolderCommand::EndSession
        | FolderCommand::Copy
        | FolderCommand::Paste
        | FolderCommand::NewTerminal
        | FolderCommand::NewTerminalInside => false,
    };
    if !runs {
        return Effect::Nothing;
    }
    let menu = FolderMenu {
        which: NrMenu::File,
        clicked: group.first().cloned().unwrap_or_default(),
        group,
    };
    run_folder(&menu, command)
}

/// Runs entry `id` of the menu bar.
fn run_bar_entry(id: &str) -> Effect {
    match menus::computers::chosen_by_keys(id) {
        Some(place) => show_computer_at(place),
        None => menus::bar_command(id).map_or(Effect::Nothing, run_bar),
    }
}

/// Runs entry `id` of menu `which`. The core does its part; the effect says what the shell
/// must do.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_menu_run(which: NrMenu, id: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    let effect = match which {
        NrMenu::Bar | NrMenu::App => run_bar_entry(&id),
        NrMenu::Computers => menus::computers::chosen(&id).map_or(Effect::Nothing, show_computer),
        // Tray entries are also what a session notification runs when clicked.
        NrMenu::Tray => match menus::session_entry(&id) {
            Some(file) => show_session_in_front(file),
            None => menus::bar_command(&id).map_or(Effect::Nothing, run_bar),
        },
        NrMenu::Sessions => match (menus::session_entry(&id), menus::end_session_entry(&id)) {
            (Some(file), _) => show_session(file),
            (_, Some(file)) => end_session_or_ask(file),
            _ => run_listed(&id)
                .unwrap_or_else(|| menus::bar_command(&id).map_or(Effect::Nothing, run_bar)),
        },
        NrMenu::StartSession => run_start_menu(&id),
        NrMenu::PageBlock => menus::page_block_command(&id).map_or(Effect::Nothing, |command| {
            crate::ffi::run_page_block_menu(command);
            Effect::Page
        }),
        NrMenu::PageTable => menus::page_table_command(&id).map_or(Effect::Nothing, |command| {
            crate::ffi::run_page_table_menu(command);
            Effect::Page
        }),
        NrMenu::Tab => run_tab(&id),
        NrMenu::Widget => {
            if with_columns(|columns| menus::widgets::choose(columns, &id))
                .flatten()
                .is_some()
            {
                changed(None)
            } else {
                Effect::Nothing
            }
        }
        NrMenu::File | NrMenu::Background => {
            let menu = FOLDER_MENU.relock().take();
            let effect = match (&menu, menus::folder_command(&id)) {
                (Some(menu), Some(command)) if menu.which == which => run_folder(menu, command),
                _ => Effect::Nothing,
            };
            // A menu that stays open can be chosen from again.
            *FOLDER_MENU.relock() = menu;
            effect
        }
    };
    hand_over(effect)
}

/// The words beside the buttons that change the space between Home's widgets.
pub fn widgets_space_words() -> &'static str {
    crate::strings::text(language(), crate::strings::key::WIDGETS_SPACE)
}

/// The commands available on this pin.
pub fn menu_widget(file: &str) -> menus::Menu {
    with_columns(|columns| menus::widgets::menu(columns, file, language()))
        .unwrap_or_else(|| menus::Menu::new("", vec![]))
}

// MARK: A tab's menu

/// The tab whose menu is open, and the drive's file it shows (`menu_tab`).
static TAB_MENU: Mutex<Option<(usize, Option<String>)>> = Mutex::new(None);

fn run_tab(id: &str) -> Effect {
    let Some((tab, file)) = TAB_MENU.relock().clone() else {
        return Effect::Nothing;
    };
    match (id, file) {
        (menus::CLOSE_TAB_ENTRY, _) if crate::ffi::nr_tab_closable(tab) => {
            crate::ffi::nr_tab_close(tab);
        }
        (menus::REOPEN_CLOSED_TAB_ENTRY, _) => crate::ffi::nr_tab_reopen_closed(),
        (_, Some(file)) => {
            return match menus::folder_command(id) {
                Some(
                    command @ (FolderCommand::Widget(_)
                    | FolderCommand::Copy
                    | FolderCommand::Share
                    | FolderCommand::Reveal),
                ) => run_folder(&FolderMenu::of_file(file), command),
                _ => Effect::Nothing,
            };
        }
        _ => return Effect::Nothing,
    }
    Effect::Changed
}

/// The context menu for a right click at (`x`, `y`) on the title bar (`menus::tab_menu`), for
/// the tab under the point; its entries run as menu 9. Empty when no tab is there.
pub fn menu_tab(x: f64, y: f64) -> menus::Menu {
    let tab = crate::window::ffi::title_bar_tab_at(x, y);
    let file = tab.and_then(|at| with_columns(|columns| columns.tab_drive_file(at)).flatten());
    let shown = file.as_ref().map(|id| menus::TabFile {
        widget: with_columns(|columns| columns.widget_action(id)).flatten(),
    });
    *TAB_MENU.relock() = tab.map(|at| (at, file));
    tab.map_or_else(
        || menus::Menu::new("", Vec::new()),
        |tab| {
            menus::tab_menu(
                crate::ffi::nr_tab_closable(tab),
                crate::ffi::nr_tab_reopenable(),
                shown,
                menus::Desktop::this(),
                language(),
            )
            .keyed_as(&menu_bar())
        },
    )
}

// MARK: The page's menus

/// The menu for block `block` of the open page, opened from its handle
/// (`menus::page_block_menu`); its entries run as menu 7.
pub fn menu_page_block(block: usize) -> menus::Menu {
    crate::ffi::page_block_kind(block).map_or_else(
        || menus::Menu::new("", Vec::new()),
        |kind| menus::page_block_menu(&kind, language()),
    )
}

/// The context menu for a cell in `row` of table `block` on the open page
/// (`menus::page_table_menu`); its entries run as menu 8.
pub fn menu_page_table(block: usize, row: usize) -> menus::Menu {
    menus::page_table_menu(row, crate::ffi::page_table_columns(block), language())
}

/// The menu for the text a right click is on (`menus::text`). The view the text is in carries
/// its entries out, by their role.
pub fn menu_text(text: menus::text::Text) -> menus::Menu {
    menus::text::menu(sent(text), language())
}

/// `text` with what this computer's system does with what is selected of it.
fn sent(text: menus::text::Text) -> menus::text::Text {
    menus::text::Text {
        sends: *SENDS.relock(),
        ..text
    }
}

/// The menu for the picture a right click is on, where no words are.
pub fn menu_picture() -> menus::Menu {
    menus::text::picture_menu(language())
}

/// The notice's title and detail for a command that acts on selected words when there are none.
pub fn nothing_selected() -> (&'static str, &'static str) {
    let say = |key| strings::text(language(), key);
    (
        say(key::MENU_NOTHING_SELECTED),
        say(key::MENU_NOTHING_SELECTED_DETAIL),
    )
}

/// The menu for a right click on a cell in `row` of table `block` on the open page: what its
/// words take (`menus::text`), then what the table does (`menu_page_table`).
pub fn menu_page_cell(text: menus::text::Text, block: usize, row: usize) -> menus::Menu {
    let mut entries = menus::text::entries(sent(text), language());
    entries.push(menus::Entry::separator());
    entries.extend(menu_page_table(block, row).entries);
    menus::Menu::new("", entries)
}

/// Formats a shell-built entry's shortcut as the core's menus do (`menus::Shortcut::text`):
/// `key` is its character, `held` its modifiers (`menus::COMMAND`…).
#[no_mangle]
pub extern "C" fn nr_shortcut_text(key: u32, held: u32) -> NrText {
    lend(
        char::from_u32(key).map_or_else(String::new, |key| menus::Shortcut::with(key, held).text()),
    )
}

// MARK: Dialogs

/// The action a dialog's confirmation performs.
#[derive(Clone, Debug)]
enum Ask {
    Rename(String),
    /// Open this locked file with the password typed.
    Unlock(std::path::PathBuf),
    /// End this terminal file's session once confirmed.
    EndSession(String),
    /// End these terminal files' sessions once confirmed.
    EndSessions(Vec<String>),
    /// Start a session with this row of the new-session menu, whose command comes from the
    /// settings file and has not run before, once confirmed.
    StartCommand(Choice),
    /// Add a row to the new-session menu running the command typed.
    AddAgent,
    /// Reach the machine typed through SSH (ADR-0019).
    AddMachine,
    /// Quit once confirmed.
    Quit,
    /// A phone's pairing code is on screen; either answer takes it off.
    Pair,
    /// Nothing: it only tells.
    Told,
    /// Pair with the computer that showed this link once confirmed.
    Join(String),
    /// Forget the paired phone with this key once confirmed.
    ForgetPhone(crate::remote::devices::Key),
}

static PROMPT: Mutex<Option<(Ask, Prompt)>> = Mutex::new(None);

/// The locked file last asked about (`nr_prompt_unlock`).
static UNLOCK_ASKED: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Lets a locked file ask for its password again, as when it is opened anew.
#[no_mangle]
pub extern "C" fn nr_unlock_forget_asked() {
    *UNLOCK_ASKED.relock() = None;
}

fn ask(ask: Ask, prompt: Prompt) -> Effect {
    *PROMPT.relock() = Some((ask, prompt));
    Effect::Prompt
}

/// Opens a rename dialog for file `id`, for a file no row of the tree shows. False when the
/// file is not there.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_prompt_rename(id: *const c_char) -> bool {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    let Some(file) = entries(std::slice::from_ref(&id)).into_iter().next() else {
        return false;
    };
    ask(
        Ask::Rename(id),
        menus::rename_prompt(&file.title, language()),
    ) == Effect::Prompt
}

/// A dialog whose keys the core handles (`dialog::keys::Dialog`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrDialog {
    /// A dialog that asks for a name.
    Prompt,
    Alert,
}

impl NrDialog {
    fn of(dialog: Dialog) -> Self {
        match dialog {
            Dialog::Prompt => Self::Prompt,
            Dialog::Alert => Self::Alert,
        }
    }

    fn dialog(self) -> Dialog {
        match self {
            Self::Prompt => Dialog::Prompt,
            Self::Alert => Dialog::Alert,
        }
    }
}

/// The dialog to show (`menus::Prompt`): its title, the sentence under it when `has_message`,
/// the field and its initial value when `has_field`, and its button labels. `dialog` selects
/// its key handling (`nr_dialog_key`): a name prompt or an alert.
#[repr(C)]
pub struct NrPrompt {
    pub dialog: NrDialog,
    pub title: NrText,
    pub message: NrText,
    pub has_message: bool,
    pub value: NrText,
    pub has_field: bool,
    pub action: NrText,
    pub cancel: NrText,
    pub destructive: bool,
    /// The field holds a password, shown as bullets.
    pub secret: bool,
}

/// The most recently requested dialog. Its text is valid until another is requested or it is
/// answered.
#[no_mangle]
pub extern "C" fn nr_prompt() -> NrPrompt {
    let prompt = PROMPT.relock();
    let empty = NrText::borrowing("");
    let Some((_, prompt)) = prompt.as_ref() else {
        return NrPrompt {
            dialog: NrDialog::Alert,
            title: NrText::borrowing(""),
            message: NrText::borrowing(""),
            has_message: false,
            value: NrText::borrowing(""),
            has_field: false,
            action: NrText::borrowing(""),
            cancel: NrText::borrowing(""),
            destructive: false,
            secret: false,
        };
    };
    NrPrompt {
        dialog: NrDialog::of(if prompt.value.is_some() {
            Dialog::Prompt
        } else {
            Dialog::Alert
        }),
        title: NrText::borrowing(&prompt.title),
        message: prompt
            .message
            .as_deref()
            .map_or(NrText::borrowing(""), NrText::borrowing),
        has_message: prompt.message.is_some(),
        value: prompt.value.as_deref().map_or(empty, NrText::borrowing),
        has_field: prompt.value.is_some(),
        action: NrText::borrowing(prompt.buttons.map_or("", |buttons| buttons.action)),
        cancel: NrText::borrowing(prompt.buttons.map_or("", |buttons| buttons.cancel)),
        destructive: prompt.destructive,
        secret: prompt.secret,
    }
}

/// Layout of the current dialog over a `width` by `height` view (`dialog::layout::PromptLayout`):
/// the panel, a prompt's close button, the title and message lines, the field background and
/// where the platform field sits on it, and the Cancel and action buttons with their labels,
/// when it has them.
pub fn prompt_layout(width: f64, height: f64) -> crate::dialog::layout::PromptLayout {
    let prompt = PROMPT
        .relock()
        .as_ref()
        .map(|(_, prompt)| prompt.clone())
        .unwrap_or(Prompt {
            title: String::new(),
            message: None,
            value: None,
            buttons: None,
            destructive: false,
            secret: false,
            code: None,
        });
    let color = crate::dialog::keys::action_text_color(
        prompt.destructive,
        crate::ffi::nr_appearance_is_dark(),
    );
    crate::dialog::layout::prompt(
        &prompt,
        width,
        height,
        color,
        &mut crate::text::typeset::width,
    )
}

/// Layout of a shell-drawn alert over a `width` by `height` view (`dialog::layout::AlertLayout`),
/// for platforms whose native alert cannot bind Return to a chosen button: `message`, `detail`
/// and `buttons` in order, with Return on `return_button`, shown in the warning colour for a
/// `critical` alert. With no buttons it gets the platform's OK.
pub fn alert_layout(
    width: f64,
    height: f64,
    message: &str,
    detail: &str,
    buttons: &[&str],
    return_button: usize,
    critical: bool,
) -> crate::dialog::layout::AlertLayout {
    let color =
        crate::dialog::keys::action_text_color(critical, crate::ffi::nr_appearance_is_dark());
    crate::dialog::layout::alert(
        message,
        detail,
        buttons,
        crate::strings::text(language(), crate::strings::key::UPDATE_OK),
        return_button,
        width,
        height,
        color,
        &mut crate::text::typeset::width,
    )
}

/// The share of its time the pairing dialog's code still has, for the line drawn around it.
/// Nothing once a phone has used the code or it has gone stale; the shell then closes the
/// dialog as Escape would.
#[no_mangle]
pub extern "C" fn nr_pair_left() -> f64 {
    crate::remote::app::invite_left()
}

/// Whether the dialog's action is enabled with `typed` in its field, since a name prompt needs
/// a name (`menus::name_of`).
///
/// # Safety
/// `typed` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_prompt_takes(typed: *const c_char) -> bool {
    // SAFETY: the caller passes a NUL-terminated string.
    let typed = unsafe { text_of(typed) };
    let prompt = PROMPT.relock();
    prompt
        .as_ref()
        .is_some_and(|(_, prompt)| prompt.value.is_none())
        || menus::name_of(&typed).is_some()
}

/// Handles the dialog's answer: its action (`taken`, with `typed` in the field) or Cancel.
/// Returns 17 when it stays open because a name is required; otherwise the dialog is closed and
/// the effect is the drive change or a notice of why it was refused.
///
/// # Safety
/// `typed` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_prompt_answer(taken: bool, typed: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes a NUL-terminated string.
    let typed = unsafe { text_of(typed) };
    let mut prompt = PROMPT.relock();
    let Some((ask, shown)) = prompt.clone() else {
        return hand_over(Effect::Nothing);
    };
    if matches!(ask, Ask::Pair) {
        crate::remote::app::withdraw_invite();
    }
    if !taken {
        *prompt = None;
        return hand_over(Effect::Nothing);
    }
    if let Ask::Unlock(path) = &ask {
        // A password is taken as typed, spaces and all.
        if typed.is_empty() {
            return hand_over(Effect::Stays);
        }
        *prompt = None;
        crate::pdf::passwords::remember(path, typed.as_bytes());
        *UNLOCK_ASKED.relock() = None;
        crate::deck::ffi::forget_read();
        return hand_over(Effect::Changed);
    }
    let name = menus::name_of(&typed);
    if shown.value.is_some() && name.is_none() {
        return hand_over(Effect::Stays);
    }
    *prompt = None;
    drop(prompt);
    hand_over(do_asked(ask, &name.unwrap_or_default()))
}

/// Does what a confirmed dialog asked, `name` being what was typed in its field.
fn do_asked(ask: Ask, name: &str) -> Effect {
    match ask {
        Ask::Rename(id) => changed(with_columns(|columns| columns.rename_id(&id, name))),
        Ask::EndSession(id) => {
            crate::ffi::end_session(&id);
            changed(None)
        }
        Ask::EndSessions(ids) => {
            for id in &ids {
                crate::ffi::end_session(id);
            }
            changed(None)
        }
        Ask::StartCommand(choice) => approve_and_start(&choice),
        Ask::AddAgent => add_agent(name),
        Ask::AddMachine => closed().unwrap_or_else(|| add_machine(name)),
        Ask::ForgetPhone(key) => match crate::remote::app::forget(&key) {
            Ok(()) => changed(None),
            Err(why) => {
                watch_open_columns();
                let title = crate::strings::text(language(), crate::strings::key::FORGET_UNSAVED);
                Effect::Toast(title, why)
            }
        },
        Ask::Join(link) => closed().unwrap_or_else(|| {
            crate::remote::app::pair_with(&link);
            changed(None)
        }),
        Ask::Quit => Effect::Quit,
        Ask::Unlock(_) | Ask::Pair | Ask::Told => changed(None),
    }
}

/// Asks for the open file's password when it is locked (`deck::ReadError::Locked`), saying so
/// when the one last typed didn't open it. Nothing when it isn't locked.
#[no_mangle]
pub extern "C" fn nr_prompt_unlock() -> NrMenuEffect {
    let Some(path) = crate::deck::ffi::opened_locked() else {
        return hand_over(Effect::Nothing);
    };
    // Once a file: not again on each redraw, nor after Cancel, until a password is typed or
    // the file opens anew (`nr_unlock_forget_asked`).
    let mut asked = UNLOCK_ASKED.relock();
    if asked.as_ref() == Some(&path) {
        return hand_over(Effect::Nothing);
    }
    *asked = Some(path.clone());
    drop(asked);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let wrong = crate::pdf::passwords::of(&path).is_some();
    hand_over(ask(
        Ask::Unlock(path),
        menus::unlock_prompt(&name, wrong, language()),
    ))
}

/// Shows a phone the pairing link as a QR code (`menus::pair_prompt`), or says why the link
/// could not start.
fn connect_phone() -> Effect {
    if let Some(closed) = closed() {
        return closed;
    }
    let shown = crate::remote::app::invite().and_then(|link| {
        let code = crate::remote::code::modules(&link).ok_or_else(String::new)?;
        Ok((link, code))
    });
    match shown {
        Ok((link, code)) => {
            *PAIR_LINK.relock() = link;
            ask(Ask::Pair, menus::pair_prompt(code, language()))
        }
        Err(why) => Effect::Toast(menus::pair_failed(language()), why),
    }
}

/// Asks which machine to reach through SSH (`menus::connect_machine_prompt`).
fn connect_machine() -> Effect {
    closed().unwrap_or_else(|| ask(Ask::AddMachine, menus::connect_machine_prompt(language())))
}

/// What takes the place of a link's dialog, or follows it when the rules came while it was open:
/// those of this computer forbid links.
fn closed() -> Option<Effect> {
    let closed = crate::rules::permit().err()?;
    Some(ask(Ask::Told, menus::closed_prompt(&closed, language())))
}

/// The pairing link the dialog last showed as a code.
static PAIR_LINK: Mutex<String> = Mutex::new(String::new());

/// The pairing link the open dialog shows, for the shell to copy when its code is pressed:
/// another computer has no camera to read the code with, so it is given the link instead.
#[no_mangle]
pub extern "C" fn nr_pair_link() -> NrText {
    static LENT: Mutex<String> = Mutex::new(String::new());
    NrText::lend_into(&LENT, PAIR_LINK.relock().clone())
}

/// The notice once the shell has copied the pairing link, which says where it goes.
#[no_mangle]
pub extern "C" fn nr_pair_copied() -> NrMenuEffect {
    hand_over(Effect::Toast(
        menus::say(language(), crate::strings::key::DIALOG_PAIR_COPIED),
        menus::say(language(), crate::strings::key::DIALOG_PAIR_COPIED_DETAIL).to_owned(),
    ))
}

/// Asks before pairing this computer with the one whose pairing link was pasted into the dialog
/// (`menus::join_prompt`), which takes the dialog's place; otherwise a notice that says where a link
/// comes from, or for this computer's own link, where it goes.
///
/// # Safety
/// `pasted` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_pair_paste(pasted: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes a NUL-terminated string.
    let pasted = unsafe { text_of(pasted) };
    if pasted.trim() == PAIR_LINK.relock().as_str() {
        return nr_pair_copied();
    }
    if let Some(invite) = crate::remote::pairing::Invite::parse(pasted.trim()) {
        crate::remote::app::withdraw_invite();
        let prompt = menus::join_prompt(&invite.host, language());
        return hand_over(ask(Ask::Join(pasted), prompt));
    }
    hand_over(Effect::Toast(
        menus::say(language(), crate::strings::key::DIALOG_PAIR_NOT_A_LINK),
        menus::say(
            language(),
            crate::strings::key::DIALOG_PAIR_NOT_A_LINK_DETAIL,
        )
        .to_owned(),
    ))
}

/// Adds the machine `ssh` reaches at what was `typed` to the paired computers, or says what an
/// SSH address looks like when that is none.
fn add_machine(typed: &str) -> Effect {
    if crate::remote::app::add_machine(typed) {
        return changed(None);
    }
    Effect::Toast(
        menus::say(language(), crate::strings::key::DIALOG_MACHINE_NOT_A_TARGET),
        menus::say(
            language(),
            crate::strings::key::DIALOG_MACHINE_NOT_A_TARGET_DETAIL,
        )
        .to_owned(),
    )
}

/// Has this computer stay reachable while the app is closed, or no longer.
fn toggle_stay() -> Effect {
    if crate::remote::stay::is_on() {
        crate::remote::stay::switch_off();
        return Effect::Changed;
    }
    match crate::remote::stay::switch_on() {
        Ok(()) => Effect::Changed,
        Err(why) => {
            let title = crate::strings::text(language(), crate::strings::key::STAY_FAILED);
            Effect::Toast(title, why)
        }
    }
}

/// Asks before forgetting the paired phone with `key` (`menus::forget_phone_prompt`). Nothing
/// when no such phone is paired now.
fn ask_to_forget_phone(key: crate::remote::devices::Key) -> Effect {
    let phones = crate::remote::app::devices();
    match phones.iter().find(|paired| paired.key == key) {
        Some(paired) => {
            let what = match paired.shown {
                true => menus::Forgotten::ComputerShownHere,
                false => menus::Forgotten::Device,
            };
            ask(
                Ask::ForgetPhone(key),
                menus::forget_phone_prompt(&paired.name, what, language()),
            )
        }
        None => Effect::Nothing,
    }
}

/// Opens the pairing dialog for a check's `phone` step. Whether it is ready to show.
pub(crate) fn prompt_pairing() -> bool {
    matches!(connect_phone(), Effect::Prompt)
}

/// Opens Connect Over SSH's dialog for a check's `machine` step. Whether it is ready to show.
pub(crate) fn prompt_machine() -> bool {
    matches!(connect_machine(), Effect::Prompt)
}

/// Quits, or confirms first while sessions are working or waiting (`menus::quit_prompt`).
fn quit_or_ask() -> Effect {
    match menus::quit_prompt(crate::ffi::sessions_at_work(), language()) {
        Some(prompt) => ask(Ask::Quit, prompt),
        None => Effect::Quit,
    }
}

/// Whether quitting now needs confirmation, for the window's close button, which uses the same
/// dialog (`nr_quit_or_ask`).
#[no_mangle]
pub extern "C" fn nr_quit_asks() -> bool {
    crate::ffi::sessions_at_work() > 0
}

/// Quits as the menu bar's Quit does: the effect is Quit, or a confirmation dialog.
#[no_mangle]
pub extern "C" fn nr_quit_or_ask() -> NrMenuEffect {
    hand_over(quit_or_ask())
}

/// Ends the session `id`, confirming first while it is working or waiting
/// (`menus::end_session_prompt`).
fn end_session_or_ask(id: &str) -> Effect {
    let Some(activity) = crate::ffi::session_activity(id) else {
        return Effect::Nothing;
    };
    let titled = |columns: &mut Columns| columns.session(id).map(|open| open.title.clone());
    let name = crate::places::with_drive_of(id, titled).flatten();
    let name = name.unwrap_or_default();
    match menus::end_session_prompt(&name, activity, language()) {
        Some(prompt) => ask(Ask::EndSession(id.to_owned()), prompt),
        None => {
            crate::ffi::end_session(id);
            changed(None)
        }
    }
}

// MARK: The drive's edits

/// A drive command from a key or the Edit menu while the tree has focus.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrDriveEdit {
    /// ⌘C: copies the selected files to the clipboard (`NrEffect::CopyFiles`).
    Copy,
    /// ⌘D: duplicates each selected file beside itself.
    Duplicate,
    /// ⌘Z: undoes the newest drive change made in the app.
    Undo,
    /// ⇧⌘Z: redoes the last undone change.
    Redo,
    /// ⌘⌫ or Delete in the tree (`NrRowIntent::Trash`): moves the selected files to the Trash at
    /// once.
    Trash,
}

/// The files selected in the tree.
fn selected_ids() -> Vec<String> {
    with_columns(|columns| columns.selected_ids()).unwrap_or_default()
}

/// The effect of an undo or redo: a redraw, a notice of why it was refused, or nothing when
/// there was nothing to do.
fn history_changed(outcome: Option<DriveResult<()>>) -> Effect {
    match outcome {
        Some(outcome) => changed(Some(outcome)),
        None => Effect::Nothing,
    }
}

/// Applies `change` to the tree's selected files; does nothing when none is selected.
fn change_selected(change: fn(&mut Columns, &[String]) -> DriveResult<()>) -> Effect {
    let ids = selected_ids();
    if ids.is_empty() {
        return Effect::Nothing;
    }
    changed(with_columns(|columns| change(columns, &ids)))
}

/// Runs drive command `edit` for the tree's selection. Copy returns `CopyFiles` with the
/// selection's paths, or `Nothing` when empty. Duplicate, Undo, Redo and Trash run here and
/// return `Changed`, `Toast` with the drive's refusal, or `Nothing` when there was nothing to
/// do.
#[no_mangle]
pub extern "C" fn nr_drive_edit(edit: NrDriveEdit) -> NrMenuEffect {
    hand_over(match edit {
        NrDriveEdit::Copy => copy_files(&selected_ids()),
        NrDriveEdit::Duplicate => change_selected(Columns::duplicate),
        NrDriveEdit::Trash => change_selected(Columns::trash),
        NrDriveEdit::Undo => history_changed(with_columns(Columns::undo).flatten()),
        NrDriveEdit::Redo => history_changed(with_columns(Columns::redo).flatten()),
    })
}

/// Copies the newline-joined `paths` into the folder the tree's selected files share, else the
/// drive's own, recorded as one undoable change. Folders are copied recursively; a name clash
/// gets a number.
///
/// # Safety
/// `paths` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_drive_paste(paths: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes a NUL-terminated string.
    let sources: Vec<PathBuf> = crate::ffi::ids_of(&unsafe { text_of(paths) })
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if sources.is_empty() {
        return hand_over(Effect::Nothing);
    }
    let into = with_columns(|columns| {
        let key = columns.computer().map(str::to_owned);
        let within = sources
            .iter()
            .all(|source| source.starts_with(columns.workspace().root()));
        (key, columns.paste_folder(), within)
    });
    hand_over(match into {
        Some((key, folder, false)) => once_here(sources, move |sources| {
            let pasted = |columns: &mut Columns| columns.copy_in(&folder, &sources);
            changed(crate::places::with_drive(key.as_deref(), pasted))
        }),
        _ => changed(with_columns(|columns| columns.paste(&sources))),
    })
}

/// Puts files `ids` on the clipboard. Those that are another computer's are asked for, so they
/// are here by the time they are pasted, wherever that is.
fn copy_files(ids: &[String]) -> Effect {
    with_paths(ids, |files| {
        let away = files
            .iter()
            .filter(|file| crate::remote::app::stands_in(file));
        away.for_each(|file| crate::remote::app::want(file));
        Effect::CopyFiles(files)
    })
}

/// Does `then` with `files`, which another program or drive is to have, once those that are
/// another computer's have come from it: at once when they are all here, else on a thread of its
/// own, whose effect the shell takes as it takes a failed Compress's. A folder of another
/// computer's has only what was looked at of it here, so its archive is to be taken instead.
fn once_here(
    files: Vec<PathBuf>,
    then: impl FnOnce(Vec<PathBuf>) -> Effect + Send + 'static,
) -> Effect {
    use crate::strings::{key, text};
    let failed = |why: &str| Effect::Toast(menus::update_failed(language()), why.to_owned());
    let is_far_folder = |file: &PathBuf| file.is_dir() && crate::remote::app::is_elsewhere(file);
    if files.iter().any(is_far_folder) {
        return failed(text(language(), key::FILE_FOLDER_ELSEWHERE));
    }
    if !files.iter().any(|file| crate::remote::app::stands_in(file)) {
        return then(files);
    }
    let started = std::thread::Builder::new()
        .name("files from another computer".to_owned())
        .spawn(move || {
            let all = files.iter().all(|file| crate::remote::app::whole(file));
            let effect = match all {
                true => then(files),
                false => failed(text(language(), key::FILE_NOT_BROUGHT)),
            };
            WORK_LEFT.relock().push_back(effect);
            crate::transport::wake();
        });
    match started {
        Ok(_) => Effect::Nothing,
        Err(why) => Effect::Toast(menus::update_failed(language()), why.to_string()),
    }
}

// MARK: Compress

/// Effects left for the shell by background drive work, oldest first, such as a failed
/// Compress notice (`nr_drive_work_take`).
static WORK_LEFT: Mutex<VecDeque<Effect>> = Mutex::new(VecDeque::new());

/// Compresses files `ids` into one zip archive beside the first (`archive`) on a background
/// thread, so the window stays responsive. Refused at once where that folder accepts no new
/// files. When complete, the drive lists the archive and records it as an undoable change; a
/// failure leaves nothing and queues a notice for the shell (`nr_drive_work_take`).
fn start_compress(ids: &[String]) -> Effect {
    if with_columns(|columns| columns.computer().is_some()) == Some(true) {
        crate::remote::app::compress_there(paths_of(ids));
        return Effect::Nothing;
    }
    let plan = match with_columns(|columns| columns.plan_compress(ids, language())) {
        Some(Ok(Some(plan))) => plan,
        Some(Err(error)) => return changed(Some(Err(error))),
        Some(Ok(None)) | None => return Effect::Nothing,
    };
    let started = std::thread::Builder::new()
        .name("compress".to_owned())
        .spawn(move || {
            let written = plan.run();
            finish_compress(&plan, written);
        });
    match started {
        Ok(_) => Effect::Nothing,
        Err(cause) => changed(Some(Err(DriveError::Failed(format!(
            "start compressing: {cause}"
        ))))),
    }
}

/// Handles a finished Compress on its thread: records and lists the archive, or queues a notice
/// of why it failed, then wakes the shell.
fn finish_compress(plan: &crate::archive::Compress, written: std::io::Result<PathBuf>) {
    let outcome = match written {
        Ok(archive) => with_columns(|columns| columns.record_made(archive)),
        Err(cause) => Some(Err(DriveError::Failed(format!(
            "compress {}: {cause}",
            plan.name
        )))),
    };
    let effect = changed(outcome);
    if matches!(effect, Effect::Toast(..)) {
        WORK_LEFT.relock().push_back(effect);
    }
    crate::transport::wake();
}

/// Leaves a notice that this computer is paired with the one called `name`, or that the code that
/// one showed was not taken (`is_paired`).
pub(crate) fn leave_paired(name: &str, is_paired: bool) {
    use crate::strings::{format, key};
    let named = [("name", name)];
    let (title, detail) = if is_paired {
        (key::DIALOG_PAIR_DONE, key::DIALOG_PAIR_DONE_DETAIL)
    } else {
        (key::DIALOG_PAIR_REFUSED, key::DIALOG_PAIR_REFUSED_DETAIL)
    };
    leave_notice(
        menus::say(language(), title),
        format(language(), detail, &named),
    );
}

/// Leaves a notice for the shell to show, of something that failed where no view waits for the
/// answer.
pub(crate) fn leave_notice(title: &'static str, detail: String) {
    WORK_LEFT.relock().push_back(Effect::Toast(title, detail));
    crate::transport::wake();
}

/// Takes the oldest effect left by background drive work: `Toast` with why a Compress failed,
/// or `Nothing` once the queue is empty. The shell calls it whenever the core wakes it
/// (`nr_transport_open`).
#[no_mangle]
pub extern "C" fn nr_drive_work_take() -> NrMenuEffect {
    let left = WORK_LEFT.relock().pop_front();
    hand_over(left.unwrap_or(Effect::Nothing))
}

// MARK: Drops

/// Handles drive files `ids` (one per line) dropped on file `target`. A
/// folder receives them by move; a running terminal that accepts drops receives their paths
/// and stays put. Anything else accepts nothing.
///
/// # Safety
/// `ids` and `target` must point to NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_folder_drop(ids: *const c_char, target: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes NUL-terminated strings.
    let (ids, target) = unsafe { (crate::ffi::ids_of(&text_of(ids)), text_of(target)) };
    let Some(entry) = entries(std::slice::from_ref(&target)).into_iter().next() else {
        return hand_over(Effect::Nothing);
    };
    if entry.kind == EntryKind::Folder {
        return hand_over(changed(with_columns(|columns| {
            columns.list_drop(&ids, Some(&target))
        })));
    }
    if !crate::ffi::file_row(&entry, &crate::ffi::running_sessions()).takes_references {
        return hand_over(Effect::Nothing);
    }
    if crate::ffi::reference_files(&target, &ids) {
        return hand_over(Effect::Changed);
    }
    hand_over(Effect::Toast(
        menus::add_failed(language()),
        menus::add_failed_detail(&entry.title, language()),
    ))
}

/// Handles a drive change's result, `refusal` (empty on success, as the file operations report
/// it): a redraw, plus a notice of why when refused.
///
/// # Safety
/// `refusal` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_refused(refusal: *const c_char) -> NrMenuEffect {
    // SAFETY: the caller passes a NUL-terminated string.
    let refusal = unsafe { text_of(refusal) };
    hand_over(if refusal.is_empty() {
        Effect::Changed
    } else {
        Effect::Toast(menus::update_failed(language()), refusal)
    })
}

/// Notice timing (`dialog::keys::TOAST_SECONDS`): how long one stays, and how many show at once
/// (a new one replaces the one showing).
#[repr(C)]
pub struct NrToastPolicy {
    pub seconds: f64,
    pub at_once: usize,
}

#[no_mangle]
pub extern "C" fn nr_toast_policy() -> NrToastPolicy {
    NrToastPolicy {
        seconds: crate::dialog::keys::TOAST_SECONDS,
        at_once: crate::dialog::keys::TOASTS_AT_ONCE,
    }
}

/// Layout of a notice with `title` and `detail` in a `width` by `height` window (from its
/// top-left), with its lines relative to the notice (`dialog::layout::ToastLayout`).
pub fn toast_layout(
    title: &str,
    detail: &str,
    width: f64,
    height: f64,
) -> crate::dialog::layout::ToastLayout {
    crate::dialog::layout::toast(
        title,
        detail,
        width,
        height,
        &mut crate::text::typeset::width,
    )
}

// MARK: A dialog's keys

static DIALOGS: Mutex<[Option<Focus>; 4]> = Mutex::new([None; 4]);

fn with_dialog<T>(dialog: Dialog, action: impl FnOnce(&mut Focus) -> T) -> Option<T> {
    DIALOGS.relock()[dialog as usize].as_mut().map(action)
}

/// A press focused control `part` of `dialog`, without the keyboard focus ring.
pub(crate) fn point_dialog(dialog: Dialog, part: usize) {
    with_dialog(dialog, |focus| focus.point(part));
}

/// Dialog `dialog` opened, by a key when `by_key`. Its initial focus is what `nr_dialog_focus`
/// reports.
#[no_mangle]
pub extern "C" fn nr_dialog_open(dialog: NrDialog, by_key: bool) {
    let dialog = dialog.dialog();
    DIALOGS.relock()[dialog as usize] = Some(Focus::open(dialog, by_key));
}

#[no_mangle]
pub extern "C" fn nr_dialog_close(dialog: NrDialog) {
    DIALOGS.relock()[dialog.dialog() as usize] = None;
}

/// Which dialog control has focus (`part`, -1 for none) and whether its ring shows.
#[repr(C)]
pub struct NrDialogFocus {
    pub part: i64,
    pub ring: bool,
}

#[no_mangle]
pub extern "C" fn nr_dialog_focus(dialog: NrDialog) -> NrDialogFocus {
    let focus = with_dialog(dialog.dialog(), |focus| *focus);
    NrDialogFocus {
        part: focus.map_or(-1, |focus| focus.focused as i64),
        ring: focus.is_some_and(|focus| focus.ring),
    }
}

/// A press focused control `part` of `dialog`, without the keyboard focus ring.
#[no_mangle]
pub extern "C" fn nr_dialog_point(dialog: NrDialog, part: usize) {
    point_dialog(dialog.dialog(), part);
}

/// The alert's Cancel button as a `part` (`dialog::keys::Dialog::Alert`).
pub const NR_ALERT_CANCEL: usize = 0;
/// The alert's action.
pub const NR_ALERT_ACTION: usize = 1;

/// What a key did in a dialog.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrDialogIntent {
    /// The dialog ignores it; pass it to the focused control.
    PassOn,
    /// Focus moved to `part`, with its ring.
    Focus,
    /// Press `part`, which performs the dialog's action (`takes`) or acts as Cancel.
    Press,
    /// Close the dialog as Cancel does.
    Close,
}

/// What a key did in a dialog, and the part involved.
#[repr(C)]
pub struct NrDialogKey {
    pub intent: NrDialogIntent,
    pub part: usize,
    pub takes: bool,
}

/// Handles a key in `dialog`. Tab (⇧Tab), Return, Space, Escape, ↓ and ↑ belong to the dialog.
#[no_mangle]
pub extern "C" fn nr_dialog_key(dialog: NrDialog, press: NrKeyPress) -> NrDialogKey {
    use crate::dialog::keys::{Intent, Key};
    let key = match press.key {
        NrKey::Tab if press.shift() => Key::BackTab,
        NrKey::Tab => Key::Tab,
        NrKey::Return => Key::Return,
        NrKey::Space => Key::Space,
        NrKey::Escape => Key::Escape,
        NrKey::Down => Key::Down,
        NrKey::Up => Key::Up,
        _ => Key::Other,
    };
    let dialog = dialog.dialog();
    let intent = with_dialog(dialog, |focus| focus.key(key)).unwrap_or(Intent::PassOn);
    let (intent, part) = match intent {
        Intent::PassOn => (NrDialogIntent::PassOn, 0),
        Intent::Focus(part) => (NrDialogIntent::Focus, part),
        Intent::Press(part) => (NrDialogIntent::Press, part),
        Intent::Close => (NrDialogIntent::Close, 0),
    };
    NrDialogKey {
        intent,
        part,
        takes: intent == NrDialogIntent::Press && dialog.takes(part),
    }
}

// MARK: A drawn menu's rows

/// A drawn menu row's kind (`menus::layout::Kind`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMenuRowKind {
    Item,
    Label,
    Separator,
}

/// A drawn menu row (`menus::layout::Row`). `shortcut` is the text beside the label, empty for
/// none; `image` means a glyph or image precedes the label; `ticked` reserves tick space (a
/// tick, a dash, or a toggle); `tight` follows the row above with no gap; `slides` is what a row
/// that is slid along a scale can be at (`menus::Slide::names`), one a line, empty for any other;
/// `detail` is muted text on a second line, empty for none.
#[repr(C)]
pub struct NrMenuItem {
    pub kind: NrMenuRowKind,
    pub title: *const c_char,
    pub shortcut: *const c_char,
    pub detail: *const c_char,
    pub image: bool,
    pub ticked: bool,
    pub submenu: bool,
    pub enabled: bool,
    pub tight: bool,
    pub slides: *const c_char,
}

/// A drawn menu's style (`menus::layout::Style`, from `menus::Menu`): `max_height` is 0 for no
/// limit, and `quiet_labels` makes labels muted headings for the rows under them.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NrMenuStyle {
    pub min_width: f64,
    pub max_height: f64,
    pub icon_size: f64,
    pub icon_gap: f64,
    pub quiet_labels: bool,
}

/// A row's part frames (`menus::layout::Place`); a missing part is an empty frame. `words` and
/// `keys` are line boxes (top, height and maximum text width); a shortcut starts at `keys`'
/// left, and what a slid row is at ends at its right.
#[repr(C)]
pub struct NrMenuRowPlace {
    pub frame: NrRect,
    pub selectable: bool,
    pub check: NrRect,
    pub icon: NrRect,
    pub caret: NrRect,
    pub words: NrRect,
    pub words_font: crate::board::ffi::NrCardFont,
    pub keys: NrRect,
    pub keys_font: crate::board::ffi::NrCardFont,
    /// An item's second line; empty for a row without one.
    pub detail: NrRect,
    pub detail_font: crate::board::ffi::NrCardFont,
    /// The scale the row is slid along, a pill as round as it is tall (`menus::layout::step_x`);
    /// empty for any other row.
    pub track: NrRect,
}

#[repr(C)]
pub struct NrMenuLayout {
    pub width: f64,
    pub height: f64,
    pub content_height: f64,
    pub places: *const NrMenuRowPlace,
    pub count: usize,
}

/// Lays out a drawn menu of `count` `items` in `style`, measuring text with the core's
/// typesetter (`typeset`). The results are valid until the next call on the same thread.
///
/// # Safety
/// `items` must point to `count` rows whose texts are NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_menu_layout(
    items: *const NrMenuItem,
    count: usize,
    style: NrMenuStyle,
) -> NrMenuLayout {
    use crate::menus::layout::{layout, Kind, Row, Style};
    thread_local! {
        static PLACES: std::cell::RefCell<Vec<NrMenuRowPlace>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let items: &[NrMenuItem] = if items.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: the caller passes `count` rows.
        unsafe { std::slice::from_raw_parts(items, count) }
    };
    let rows: Vec<Row> = items
        .iter()
        .map(|item| Row {
            kind: match item.kind {
                NrMenuRowKind::Item => Kind::Item,
                NrMenuRowKind::Label => Kind::Label,
                NrMenuRowKind::Separator => Kind::Separator,
            },
            // SAFETY: the caller passes NUL-terminated strings.
            title: unsafe { text_of(item.title) },
            shortcut: unsafe { text_of(item.shortcut) },
            // SAFETY: the same.
            detail: unsafe { text_of(item.detail) },
            image: item.image,
            ticked: item.ticked,
            submenu: item.submenu,
            enabled: item.enabled,
            tight: item.tight,
            // SAFETY: the same.
            slides: unsafe { text_of(item.slides) }
                .lines()
                .map(str::to_owned)
                .collect(),
        })
        .collect();
    let style = Style {
        min_width: style.min_width,
        max_height: style.max_height,
        icon_size: style.icon_size,
        icon_gap: style.icon_gap,
        quiet_labels: style.quiet_labels,
    };
    let placed = layout(&rows, &style, &mut |text, font| {
        crate::text::typeset::width(text, font)
    });
    let rect = |frame: crate::board::Frame| NrRect {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
    };
    let font = |font: crate::board::card::Font| crate::board::ffi::NrCardFont {
        size: font.size,
        weight: font.weight,
        mono: font.mono,
        slanted: font.slanted,
        tabular: font.tabular,
    };
    let places: Vec<NrMenuRowPlace> = placed
        .places
        .iter()
        .map(|place| NrMenuRowPlace {
            frame: rect(place.frame),
            selectable: place.selectable,
            check: rect(place.check),
            icon: rect(place.icon),
            caret: rect(place.caret),
            words: rect(place.words),
            words_font: font(place.words_font),
            keys: rect(place.keys),
            keys_font: font(place.keys_font),
            detail: rect(place.detail),
            detail_font: font(crate::menus::layout::DETAIL_FONT),
            track: rect(place.track),
        })
        .collect();
    PLACES.with_borrow_mut(|lent| {
        *lent = places;
        NrMenuLayout {
            width: placed.width,
            height: placed.height,
            content_height: placed.content_height,
            places: lent.as_ptr(),
            count: lent.len(),
        }
    })
}

// MARK: A drawn menu's keys and place

/// A row of the deepest open drawn menu, for key handling.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NrMenuRow {
    pub selectable: bool,
    pub has_submenu: bool,
    /// It is slid along a scale.
    pub slides: bool,
}

fn rows_of(rows: *const NrMenuRow, count: usize) -> Vec<crate::menus::keys::Row> {
    if rows.is_null() || count == 0 {
        return Vec::new();
    }
    // SAFETY: the caller passes `count` rows.
    let rows: &[NrMenuRow] = unsafe { std::slice::from_raw_parts(rows, count) };
    rows.iter()
        .map(|row| crate::menus::keys::Row {
            selectable: row.selectable,
            has_submenu: row.has_submenu,
            slides: row.slides,
        })
        .collect()
}

/// What a key did in an open drawn menu.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMenuIntent {
    Nothing,
    /// Every menu closes.
    CloseAll,
    /// Highlight `row`.
    Light,
    /// Open `row`'s submenu now and highlight its first selectable row.
    OpenSubmenu,
    /// Choose `row`.
    Choose,
    /// Close the deepest submenu.
    CloseSubmenu,
    /// Slide `row` a step down its scale, or up it.
    SlideDown,
    SlideUp,
}

/// What a key did in an open drawn menu, and the row involved.
#[repr(C)]
pub struct NrMenuKey {
    pub intent: NrMenuIntent,
    pub row: usize,
}

/// Handles a key while a drawn menu is open; Escape, the arrows and Return belong to the menu.
/// `rows` are the deepest menu's `count` rows, `lit` the highlighted one (-1 for none), and
/// `depth` the number of menus open under it.
///
/// # Safety
/// `rows` must point to `count` rows.
#[no_mangle]
pub unsafe extern "C" fn nr_menu_key(
    press: NrKeyPress,
    rows: *const NrMenuRow,
    count: usize,
    lit: i64,
    depth: usize,
) -> NrMenuKey {
    use crate::menus::keys::{key_intent, Intent, Key};
    let key = match press.key {
        NrKey::Escape => Key::Escape,
        NrKey::Down => Key::Down,
        NrKey::Up => Key::Up,
        NrKey::Right => Key::Right,
        NrKey::Left => Key::Left,
        NrKey::Return => Key::Return,
        _ => Key::Other,
    };
    let (intent, row) =
        match key_intent(key, &rows_of(rows, count), usize::try_from(lit).ok(), depth) {
            Intent::Nothing => (NrMenuIntent::Nothing, 0),
            Intent::CloseAll => (NrMenuIntent::CloseAll, 0),
            Intent::Light(row) => (NrMenuIntent::Light, row),
            Intent::OpenSubmenu(row) => (NrMenuIntent::OpenSubmenu, row),
            Intent::Choose(row) => (NrMenuIntent::Choose, row),
            Intent::CloseSubmenu => (NrMenuIntent::CloseSubmenu, 0),
            Intent::SlideDown(row) => (NrMenuIntent::SlideDown, row),
            Intent::SlideUp(row) => (NrMenuIntent::SlideUp, row),
        };
    NrMenuKey { intent, row }
}

/// The row highlighted when a submenu opens from the keyboard, or -1.
///
/// # Safety
/// `rows` must point to `count` rows.
#[no_mangle]
pub unsafe extern "C" fn nr_menu_first_row(rows: *const NrMenuRow, count: usize) -> i64 {
    crate::menus::keys::first_selectable(&rows_of(rows, count)).map_or(-1, |row| row as i64)
}

/// How hovering a row affects the submenus (`menus::keys::hover`).
#[repr(C)]
pub struct NrMenuHover {
    pub close_deeper: bool,
    pub open: bool,
}

/// The pointer is over a drawn menu row (`over`; `row` and `enabled` describe it) or over none.
/// `deeper_open` says a submenu is open under this menu, and `deeper_is_rows` that it belongs
/// to this row.
#[no_mangle]
pub extern "C" fn nr_menu_hover(
    over: bool,
    row: NrMenuRow,
    enabled: bool,
    deeper_open: bool,
    deeper_is_rows: bool,
) -> NrMenuHover {
    let row = over.then_some(crate::menus::keys::Row {
        selectable: row.selectable,
        has_submenu: row.has_submenu,
        slides: row.slides,
    });
    let hover = crate::menus::keys::hover(row, enabled, deeper_open, deeper_is_rows);
    NrMenuHover {
        close_deeper: hover.close_deeper,
        open: hover.open,
    }
}

/// Whether a highlighted row stays highlighted as the pointer leaves its menu.
#[no_mangle]
pub extern "C" fn nr_menu_stays_lit(has_submenu: bool) -> bool {
    crate::menus::keys::stays_lit_on_exit(has_submenu)
}

/// Where a drawn menu opens (`menus::keys::place`): its lower-left corner, its slide-in direction
/// (in units of `nr_motion_number(Slide)`), and the point it grows from.
#[repr(C)]
pub struct NrMenuPlace {
    pub x: f64,
    pub y: f64,
    pub slide_x: f64,
    pub slide_y: f64,
    pub origin_x: f64,
    pub origin_y: f64,
}

/// Places a `width` × `height` menu `gap` from `anchor` inside `bounds`, on the side it `opens`,
/// snapped to device pixels at `scale` per point. Rectangles have y increasing upwards.
#[no_mangle]
pub extern "C" fn nr_menu_place(
    anchor: NrRect,
    width: f64,
    height: f64,
    bounds: NrRect,
    gap: f64,
    opens: crate::menus::keys::Opens,
    scale: f64,
) -> NrMenuPlace {
    let placed = crate::menus::keys::place(
        keys_rect(anchor),
        width,
        height,
        keys_rect(bounds),
        gap,
        opens,
        scale,
    );
    NrMenuPlace {
        x: placed.x,
        y: placed.y,
        slide_x: placed.slide_x,
        slide_y: placed.slide_y,
        origin_x: placed.origin_x,
        origin_y: placed.origin_y,
    }
}

/// The height a menu `height` tall is drawn at when placed `nr_menu_place`'s way beside
/// `anchor` inside `bounds`, on the side it `opens`: whole when it fits, else cut so its rows
/// scroll (`menus::keys::fitted_height`). Rectangles have y increasing upwards.
#[no_mangle]
pub extern "C" fn nr_menu_fitted_height(
    anchor: NrRect,
    height: f64,
    bounds: NrRect,
    opens: crate::menus::keys::Opens,
) -> f64 {
    crate::menus::keys::fitted_height(keys_rect(anchor), height, keys_rect(bounds), opens)
}

/// `rect` as the menu keys' placement reads it.
fn keys_rect(rect: NrRect) -> crate::menus::keys::Rect {
    crate::menus::keys::Rect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

/// The scroll offset that brings the row from `top` to `bottom` into a menu drawn `height` tall
/// over `content` and scrolled to `offset` (`menus::keys::revealed`).
#[no_mangle]
pub extern "C" fn nr_menu_revealed(
    offset: f64,
    height: f64,
    content: f64,
    top: f64,
    bottom: f64,
) -> f64 {
    crate::menus::keys::revealed(offset, height, content, top, bottom)
}

/// The lower edge of a menu redrawn in another's place, keeping its `top` and no lower than
/// `bottom`.
#[no_mangle]
pub extern "C" fn nr_menu_replacing_y(top: f64, height: f64, bottom: f64) -> f64 {
    crate::menus::keys::place_replacing(0.0, top, height, bottom).1
}

/// Highlight opacity for the hovered row (`menus::keys::light`).
#[no_mangle]
pub extern "C" fn nr_menu_light(destructive: bool, dark: bool) -> f64 {
    crate::menus::keys::light(destructive, dark)
}
