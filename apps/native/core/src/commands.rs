//! The command palette (⌘K): finds anything by name. It ranks the commands the current screen
//! offers by `score`: the drive's from `drive_commands` and one for each running session from
//! `session_commands`. Once something is typed it also finds the items of the app's own menus
//! (`menu_commands`) and the drive's files and folders (`files`), walked afresh each time it opens.

pub mod files;

use crate::glyph::Glyph;
use crate::menus::{self, BarCommand};
use crate::strings::{self, key};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: String,
    pub title: String,
    /// Group heading: "Workspace" or "Sessions".
    pub group: String,
    /// Words that find the command besides its title.
    pub keywords: Vec<String>,
    /// The shortcut's text (`menus::Shortcut::text` of the menu item), or empty.
    pub shortcut: String,
    /// Fainter words after the title: the folder a file or session is in. May be empty.
    pub detail: String,
    /// The glyph before the title, as a tree row has one before its name.
    pub glyph: Glyph,
}

impl Command {
    fn new(
        id: &str,
        title: &str,
        group: &str,
        keywords: &[&str],
        shortcut: &str,
        glyph: Glyph,
    ) -> Self {
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
            group: group.to_owned(),
            keywords: keywords.iter().map(|&keyword| keyword.to_owned()).collect(),
            shortcut: shortcut.to_owned(),
            detail: String::new(),
            glyph,
        }
    }

    /// The group heading in capitals, as displayed.
    pub fn heading(&self) -> String {
        self.group.to_uppercase()
    }
}

/// Commands offered while the drive is open: toggle hidden files (Finder's shortcut) and change
/// the drive folder. Titles are in `language`; keywords stay English. Their keys are those the
/// menu `bar` has.
pub fn drive_commands(bar: &[menus::Menu], language: &str) -> Vec<Command> {
    let group = strings::text(language, key::PALETTE_GROUP_WORKSPACE);
    let keys = |id: &str| {
        let entry = bar.iter().find_map(|menu| menu.find(id));
        entry.map_or("", |entry| entry.shortcut.as_str())
    };
    vec![
        Command::new(
            "drive.toggle-hidden-files",
            strings::text(language, key::MENU_HIDDEN_FILES),
            group,
            &["dot", "dotfiles", "invisible"],
            keys("hidden-files"),
            Glyph::Eye,
        ),
        Command::new(
            "drive.change-folder",
            strings::text(language, key::MENU_CHANGE_DRIVE_FOLDER),
            group,
            &["drive", "folder", "workspace", "location", "move"],
            "",
            Glyph::FolderOpen,
        ),
        Command::new(
            "drive.start-terminal",
            strings::text(language, key::MENU_NEW_TERMINAL),
            group,
            &["terminal", "shell", "agent", "session", "start"],
            keys(menus::START_TERMINAL_ENTRY),
            Glyph::TerminalPlus,
        ),
    ]
}

/// One command for each session in `running`, in the sessions list's order, under the
/// "Sessions" heading: titled by the session's task or terminal name with its folder after it,
/// and found by its agent, terminal name and folder too. Its id is its sessions menu entry's
/// (`menus::session_entry_of`), and choosing it shows the session as that row does.
pub fn session_commands(running: &[crate::sessions::Running], language: &str) -> Vec<Command> {
    let group = strings::text(language, key::PALETTE_GROUP_SESSIONS);
    crate::sessions::grouped(running)
        .into_iter()
        .flat_map(|(_, listed)| listed)
        .map(|session| Command {
            id: crate::menus::session_entry_of(&session.id),
            title: crate::sessions::heading_of(session).to_owned(),
            group: group.to_owned(),
            keywords: [&session.agent, &session.name, &session.folder]
                .into_iter()
                .filter(|word| !word.is_empty())
                .cloned()
                .collect(),
            shortcut: String::new(),
            detail: session.folder.clone(),
            glyph: Glyph::TerminalWindow,
        })
        .collect()
}

/// The start of the command id of a menu bar item, before the item's own id.
const MENU_ID: &str = "menu:";

/// The menu bar item a command id runs, by the item's own id.
pub fn menu_item_of(id: &str) -> Option<&str> {
    id.strip_prefix(MENU_ID)
}

/// What the menus of `bar` offer now that nothing else in the window does, each under its menu's
/// name, so that one is found by a person who knows what it is called. An item that is off,
/// hidden or the system's own is left out, and so is one the palette has a command for already.
pub fn menu_commands(bar: &[menus::Menu]) -> Vec<Command> {
    bar.iter()
        .flat_map(|menu| {
            menu.entries.iter().flat_map(|entry| match &entry.submenu {
                Some(more) => (more.entries.iter())
                    .filter_map(|under| menu_command(under, &menu.title, Some(&entry.title)))
                    .collect(),
                None => Vec::from_iter(menu_command(entry, &menu.title, None)),
            })
        })
        .collect()
}

/// The command of the menu item `entry`, or none (`menu_commands`). One of a submenu is titled with
/// what the submenu is called first: "Forget Device: iPhone".
fn menu_command(entry: &menus::Entry, menu: &str, submenu: Option<&str>) -> Option<Command> {
    if entry.hidden || !entry.enabled {
        return None;
    }
    let (glyph, keywords): (Glyph, &[&str]) = match menus::bar_command(&entry.id)? {
        BarCommand::ShowSettings => (Glyph::Gear, &["preferences", "theme", "appearance"]),
        BarCommand::EditShortcuts => (Glyph::Gear, &["keys", "keybindings", "hotkeys", "bindings"]),
        BarCommand::CheckForUpdates => (Glyph::ArrowCircleUp, &["version", "upgrade"]),
        BarCommand::ConnectPhone => (Glyph::Monitor, &["pair", "phone", "computer", "code"]),
        BarCommand::ConnectMachine => (Glyph::Monitor, &["server", "remote"]),
        BarCommand::ForgetPhone(_) => (Glyph::Monitor, &["unpair", "phone", "computer"]),
        // On, it has the menu's own mark.
        BarCommand::ToggleStay if entry.check == menus::Check::On => (Glyph::Check, &["remote"]),
        BarCommand::ToggleStay => (Glyph::Monitor, &["remote"]),
        BarCommand::ToggleSidebar => (Glyph::Sidebar, &[]),
        BarCommand::ToggleWidgets | BarCommand::EditWidgets | BarCommand::Widget(_) => {
            (Glyph::SquaresFour, &[])
        }
        BarCommand::ToggleSource => (Glyph::Code, &[]),
        BarCommand::Turn { .. } => (Glyph::Image, &[]),
        BarCommand::Reload => (Glyph::Reload, &["refresh"]),
        BarCommand::OpenLocation => (Glyph::Globe, &["web", "address"]),
        BarCommand::OpenInBrowser => (Glyph::ArrowSquareOut, &[]),
        BarCommand::Zoom(_) => (Glyph::MagnifyingGlass, &["size"]),
        BarCommand::OpenDiagnosticLogs | BarCommand::OpenAcknowledgements => (Glyph::FileText, &[]),
        BarCommand::OpenHelp => (Glyph::Globe, &["website"]),
        BarCommand::Quit => (Glyph::Close, &["exit"]),
        // Search itself, what is a command of its own, and what acts on the files or the words
        // selected, which their own menus offer.
        _ => return None,
    };
    let title = match submenu {
        Some(of) => format!("{of}: {}", entry.title),
        None => entry.title.clone(),
    };
    let id = format!("{MENU_ID}{}", entry.id);
    Some(Command::new(
        &id,
        &title,
        menu,
        keywords,
        &entry.shortcut,
        glyph,
    ))
}

/// Score for a substring match. Every stronger kind of match scores higher.
const SUBSTRING_SCORE: u32 = 400;
/// The least score for a word or a part of one, in the title or a keyword. Letters only in order
/// score less.
const KEYWORD_SCORE: u32 = 200;

/// Scores the needle's letters appearing in order. Fewer gaps score higher; 0 if any is missing.
/// Reads the haystack once and keeps nothing, since the palette scores every file's name with it
/// at each key.
fn subsequence_score(haystack: &str, needle: &str) -> u32 {
    let mut rest = haystack.chars();
    let mut gaps = 0usize;
    for wanted in needle.chars() {
        let Some(skipped) = rest.position(|letter| letter == wanted) else {
            return 0;
        };
        gaps += skipped;
    }
    (40i64 - gaps as i64).max(1) as u32
}

/// Scores a text against a lowercased needle, best to worst: exact, prefix, word start,
/// substring, then in-order letters. Words start after a space, `-`, `_`, `:` or `/`.
pub fn score_text(text: &str, needle: &str) -> u32 {
    score_lowered(&text.to_lowercase(), needle)
}

/// `score_text` for a text already lowercased.
fn score_lowered(value: &str, needle: &str) -> u32 {
    if value == needle {
        return 1000;
    }
    if value.starts_with(needle) {
        return 800;
    }
    if value
        .split(|letter: char| letter.is_whitespace() || "-_:/".contains(letter))
        .any(|word| word.starts_with(needle))
    {
        return 600;
    }
    if value.contains(needle) {
        return SUBSTRING_SCORE;
    }
    subsequence_score(value, needle)
}

/// A command's score for `query`, from its title or else its keywords.
pub fn score(command: &Command, query: &str) -> u32 {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return 1;
    }
    let title = score_text(&command.title, &needle);
    if title >= SUBSTRING_SCORE {
        return title;
    }
    if command
        .keywords
        .iter()
        .any(|keyword| keyword.to_lowercase().starts_with(&needle))
    {
        return KEYWORD_SCORE + 100;
    }
    if command
        .keywords
        .iter()
        .any(|keyword| keyword.to_lowercase().contains(&needle))
    {
        return KEYWORD_SCORE;
    }
    title
}

/// Matching commands, best first, each group's together (`grouped`). Ties keep their order.
pub fn rank(commands: &[Command], query: &str) -> Vec<Command> {
    grouped(scored(commands, query))
}

/// The commands that match `query`, with their scores, in their order.
fn scored(commands: &[Command], query: &str) -> Vec<(u32, Command)> {
    commands
        .iter()
        .map(|command| (score(command, query), command.clone()))
        .filter(|(score, _)| *score > 0)
        .collect()
}

/// `scored` commands best first, with each group's rows together under one heading: the groups
/// in the order of their best match, and within a group best first. Ties keep their order, so
/// the first row is always the best match.
fn grouped(mut scored: Vec<(u32, Command)>) -> Vec<Command> {
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let mut groups: Vec<Vec<Command>> = Vec::new();
    for (_, command) in scored {
        match groups
            .iter_mut()
            .find(|rows| rows[0].group == command.group)
        {
            Some(rows) => rows.push(command),
            None => groups.push(vec![command]),
        }
    }
    groups.into_iter().flatten().collect()
}

/// The start of a file's or folder's command id, before its path.
const FILE_ID: &str = "file:";
/// The start of the command id that opens a web address in a web tab, before the address.
const WEB_ID: &str = "web:";

/// The row that opens what is typed in a web tab, first, when it reads as a web address
/// (`web::typed_address`) where web tabs are (ADR-0028): Search ⌘K then opens a page as an
/// address field does. Words are not searched for on the web from here: every query would
/// grow a row nobody asked for.
fn web_row(query: &str, language: &str) -> Option<Command> {
    if !crate::web::TABS {
        return None;
    }
    let address = crate::web::typed_address(query)?;
    let group = strings::text(language, key::PALETTE_GROUP_WEB);
    let mut row = Command::new(
        &format!("{WEB_ID}{address}"),
        query.trim(),
        group,
        &[],
        "",
        Glyph::Globe,
    );
    row.detail = strings::text(language, key::PALETTE_OPEN_WEB).to_owned();
    Some(row)
}

/// The address a web row's command (`web_row`) opens.
pub fn web_of(id: &str) -> Option<&str> {
    id.strip_prefix(WEB_ID)
}

/// The path a file's or folder's command (`Files`) opens.
pub fn file_of(id: &str) -> Option<&Path> {
    id.strip_prefix(FILE_ID).map(Path::new)
}

/// At most this many files and folders are listed for what is typed: more is a list nobody
/// reads, and a closer name is typed faster than it is scrolled to.
pub const MOST_FILES: usize = 50;

/// The drive's files and folders the palette finds (`files`), and what it needs to list them.
pub struct Files {
    walk: files::Walk,
    /// The drive's folder.
    drive: PathBuf,
    /// The person's icon choices, so a row's glyph is its tree row's.
    icons: crate::settings::icons::Icons,
    /// The "Files" heading, in the interface language.
    group: String,
    /// How many files had arrived when the rows were last ranked.
    ranked: usize,
}

impl Files {
    /// The drive's files from `walk`, the drive at `drive`, under the heading `group`.
    pub(crate) fn new(
        walk: files::Walk,
        drive: PathBuf,
        icons: crate::settings::icons::Icons,
        group: &str,
    ) -> Self {
        Self {
            walk,
            drive,
            icons,
            group: group.to_owned(),
            ranked: 0,
        }
    }

    /// The best matches for `query` as commands, with their scores: each titled as its tree
    /// row is, its folder after it and its tree row's glyph before it.
    fn scored(&mut self, query: &str) -> Vec<(u32, Command)> {
        self.ranked = self.walk.count();
        let needle = query.trim().to_lowercase();
        self.walk
            .best(&needle, MOST_FILES)
            .into_iter()
            .map(|(score, found)| (score, self.command(&found)))
            .collect()
    }

    /// A found file's or folder's row: titled as its tree row is, with its tree row's glyph,
    /// the person's choice first. Its id holds its path, which the walk found to be Unicode
    /// text (`files::Found::at`).
    fn command(&self, found: &files::Found) -> Command {
        let path = self.drive.join(found.relative());
        let glyph = self
            .icons
            .icon(found.relative(), found.kind == files::Kind::Folder)
            .unwrap_or(found.glyph);
        Command {
            id: format!("{FILE_ID}{}", path.display()),
            title: crate::workspace::format_title(found.name()).to_owned(),
            group: self.group.clone(),
            keywords: Vec::new(),
            shortcut: String::new(),
            detail: found.within().to_owned(),
            glyph,
        }
    }

    /// Whether enough more files arrived since the rows were last ranked to rank them again
    /// (`files::Walk::grew_since`).
    fn grew(&self) -> bool {
        self.walk.grew_since(self.ranked)
    }
}

/// Placeholder text for the empty search field.
pub fn placeholder(language: &str) -> &'static str {
    strings::text(language, key::PALETTE_PLACEHOLDER)
}

/// Key label shown at the end of the search row; it closes the palette.
pub const ESCAPE_KEY: &str = "Esc";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteKey {
    Down,
    Up,
    Return,
    Escape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAnswer {
    /// Redraw: the selection moved, or there was nothing to run.
    Redraw,
    /// Close the palette and run the command with this id.
    Run(String),
    Close,
}

/// A rectangle in points from the window's top-left corner, y downwards.
pub type Rect = crate::board::Frame;

/// An open palette: the commands offered when it opened, the drive's files as they arrive, the
/// matching ones, best first, and the selected row, which ↑ and ↓ move with wraparound. The
/// list scrolls, keeping the selected row in view.
pub struct Palette {
    offered: Vec<Command>,
    /// Found once something is typed, by a word or a part of one (`menu_commands`).
    menus: Vec<Command>,
    files: Option<Files>,
    query: String,
    rows: Vec<Command>,
    active: usize,
    /// How far the list is scrolled, in points, and the most it can be at the last layout.
    scroll: f64,
    most_scroll: f64,
    /// The selected row moved by a key, so the next layout scrolls it into view.
    reveal: bool,
    /// The person moved the selection since the last search, by a key or the pointer, so rows
    /// ranked in later keep it on the row they chose.
    chosen: bool,
    panel: Rect,
    frames: Vec<Rect>,
}

impl Palette {
    /// Opens with every offered command listed and the first selected.
    pub fn open(offered: Vec<Command>) -> Self {
        let mut palette = Self {
            offered,
            menus: Vec::new(),
            files: None,
            query: String::new(),
            rows: Vec::new(),
            active: 0,
            scroll: 0.0,
            most_scroll: 0.0,
            reveal: false,
            chosen: false,
            panel: Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            frames: Vec::new(),
        };
        palette.search("");
        palette
    }

    /// Finds the menus' items too, from now on (`menu_commands`). They aren't listed before
    /// something is typed, and not for letters that are only in order: they would fill every list.
    pub fn find_menus(&mut self, items: Vec<Command>) {
        self.menus = items;
        self.search(&self.query.clone());
    }

    /// Finds the drive's files too, from now on.
    pub fn find_files(&mut self, files: Files) {
        self.files = Some(files);
        self.search(&self.query.clone());
    }

    /// Ranks the offered commands and the files for `query`, selects the best match and
    /// scrolls to the top.
    pub fn search(&mut self, query: &str) {
        query.clone_into(&mut self.query);
        self.rows = self.ranked();
        self.active = 0;
        self.scroll = 0.0;
        self.chosen = false;
    }

    fn ranked(&mut self) -> Vec<Command> {
        let items = scored(&self.menus, &self.query).into_iter();
        let mut scored = scored(&self.offered, &self.query);
        if let Some(files) = &mut self.files {
            scored.extend(files.scored(&self.query));
        }
        // Last, so that on a tie what is the person's own comes first.
        scored.extend(items.filter(|(score, _)| *score >= KEYWORD_SCORE));
        let mut rows = grouped(scored);
        if let Some(web) = web_row(&self.query, crate::ffi::interface_language()) {
            rows.insert(0, web);
        }
        rows
    }

    /// Ranks again when enough more files arrived since the last ranking (`Files::grew`).
    /// Until the person moves the selection the best match stays selected, at the top; after,
    /// the row they chose stays selected while it still matches, and else the best match is
    /// selected and shown. Returns whether the rows changed.
    pub fn refresh(&mut self) -> bool {
        if !self.files.as_ref().is_some_and(Files::grew) {
            return false;
        }
        let selected = self.rows.get(self.active).map(|row| row.id.clone());
        self.rows = self.ranked();
        let kept = selected
            .filter(|_| self.chosen)
            .and_then(|id| self.rows.iter().position(|row| row.id == id));
        let active = kept.unwrap_or(0);
        self.reveal |= active != self.active;
        self.active = active;
        true
    }

    /// Scrolls the list `by` points down (up when negative), within its ends at the last
    /// layout. Returns whether it moved.
    pub fn scroll_by(&mut self, by: f64) -> bool {
        let scroll = (self.scroll + by).clamp(0.0, self.most_scroll);
        let moved = scroll != self.scroll;
        self.scroll = scroll;
        moved
    }

    pub fn rows(&self) -> &[Command] {
        &self.rows
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn key(&mut self, key: PaletteKey) -> PaletteAnswer {
        let count = self.rows.len();
        self.reveal = true;
        self.chosen = true;
        match key {
            PaletteKey::Down if count > 0 => self.active = (self.active + 1) % count,
            PaletteKey::Up if count > 0 => self.active = (self.active + count - 1) % count,
            PaletteKey::Down | PaletteKey::Up => self.active = 0,
            PaletteKey::Return => {
                return self
                    .rows
                    .get(self.active)
                    .map_or(PaletteAnswer::Redraw, |command| {
                        PaletteAnswer::Run(command.id.clone())
                    });
            }
            PaletteKey::Escape => return PaletteAnswer::Close,
        }
        PaletteAnswer::Redraw
    }

    /// Selects the row under the pointer. Returns whether the selection changed.
    pub fn point(&mut self, row: usize) -> bool {
        let changed = row < self.rows.len() && row != self.active;
        if changed {
            self.active = row;
            self.chosen = true;
        }
        changed
    }

    /// Lays out the palette in a `width` × `height` window. The panel is 448 pt wide (narrower
    /// in small windows) with its top 18% down. Below a 44 pt search row and a divider come
    /// 28 pt rows inset 4 pt, grouped under 14 pt headings with 4 pt above and below and 4 pt
    /// between groups. With no matches, a 64 pt band holds the message. The list scrolls past
    /// 320 pt; after a key it scrolls just far enough to show the selected row, with its
    /// group's heading when it is the group's first.
    pub fn layout(&mut self, width: f64, height: f64) {
        let panel_width = PANEL_WIDTH.min(width - 32.0);
        let mut bottom = LIST_TOP + 4.0;
        self.frames.clear();
        if self.rows.is_empty() {
            bottom += 24.0 + 16.0 + 24.0;
        } else {
            bottom = self.lay_out_rows(panel_width, bottom) + 4.0;
        }
        bottom += 4.0 + 2.0;
        self.panel = Rect {
            x: ((width - panel_width) / 2.0).round(),
            y: (height * 0.18).round(),
            width: panel_width,
            height: bottom.min(LIST_TOP + LIST_MAX_HEIGHT + 2.0),
        };
        self.most_scroll = bottom - self.panel.height;
        if std::mem::take(&mut self.reveal) {
            self.reveal_active();
        }
        self.scroll = self.scroll.clamp(0.0, self.most_scroll);
        for frame in &mut self.frames {
            frame.x += self.panel.x + 1.0;
            frame.y += self.panel.y + 1.0 - self.scroll;
        }
    }

    /// Scrolls so the selected row, laid out from the panel's top and not yet scrolled, shows
    /// whole between the divider and the panel's bottom, 4 pt in from each.
    fn reveal_active(&mut self) {
        let Some((row, headed)) = self.row_frame(self.active) else {
            return;
        };
        let above = 4.0 + if headed { HEADING_ROOM } else { 0.0 };
        let shown = self.panel.height - 2.0;
        if row.y - above < self.scroll + LIST_TOP {
            self.scroll = row.y - above - LIST_TOP;
        } else if row.y + row.height + 4.0 > self.scroll + shown {
            self.scroll = row.y + row.height + 4.0 - shown;
        }
    }

    /// Frames the rows from `top` down, relative to the panel's top-left, leaving room for
    /// group headings. Returns the bottom of the last row.
    fn lay_out_rows(&mut self, panel_width: f64, top: f64) -> f64 {
        let mut bottom = top;
        let mut group = "";
        for row in &self.rows {
            if row.group != group {
                if !group.is_empty() {
                    bottom += 4.0;
                }
                bottom += HEADING_ROOM;
                group = &row.group;
            }
            self.frames.push(Rect {
                x: 4.0,
                y: bottom,
                width: panel_width - 2.0 - 8.0,
                height: ROW_HEIGHT,
            });
            bottom += ROW_HEIGHT;
        }
        bottom
    }

    pub fn panel(&self) -> Rect {
        self.panel
    }

    /// The row's frame from the last layout, and whether a group heading sits above it.
    pub fn row_frame(&self, row: usize) -> Option<(Rect, bool)> {
        let frame = *self.frames.get(row)?;
        let heading = row == 0 || self.rows[row - 1].group != self.rows[row].group;
        Some((frame, heading))
    }
}

const PANEL_WIDTH: f64 = 448.0;
const SEARCH_HEIGHT: f64 = 44.0;
/// The list's top inside the panel's border: under the search row and its 1 pt divider.
const LIST_TOP: f64 = SEARCH_HEIGHT + 1.0;
const HEADING_HEIGHT: f64 = 14.0;
/// A group heading's height with 4 pt above and below it.
const HEADING_ROOM: f64 = 4.0 + HEADING_HEIGHT + 4.0;
const ROW_HEIGHT: f64 = 28.0;
const LIST_MAX_HEIGHT: f64 = 320.0;

// MARK: The palette's parts

use crate::board::card::Font;
use crate::dialog::layout::{Line, Measure};
use crate::geometry::Rect as Place;
use crate::theme::Token;

/// Search row, inside the 1 px border: a 16 pt magnifier 12 pt in and 14 pt down; the field
/// 8 pt after it, 12 pt down on a 20 px line, ending 8 pt before the "Esc" key; the key 12 pt
/// from the end, 13 pt down and 18 pt tall, its label 4 pt in and 2 pt down on a 14 px line.
const MAGNIFIER: f64 = 16.0;
const MAGNIFIER_IN: f64 = 12.0;
const MAGNIFIER_DOWN: f64 = 14.0;
const FIELD_DOWN: f64 = 12.0;
const FIELD_LINE: f64 = 20.0;
const FIELD_GAP: f64 = 8.0;
const KEY_END: f64 = 12.0;
const KEY_DOWN: f64 = 13.0;
const KEY_HEIGHT: f64 = 18.0;
const KEY_PADDING: f64 = 4.0;
const KEY_WORDS_DOWN: f64 = 2.0;
const KEY_LINE: f64 = 14.0;
const KEY_FONT: Font = Font::mono(10.0);
/// Key labels use the muted colour at 70%.
const KEY_OPACITY: f64 = 0.7;
/// A row's 16 pt glyph 8 pt in and 6 pt down; its title 8 pt after the glyph and 6 pt down on a
/// 16 px line, then its detail 8 pt after the title, fainter. The shortcut key sits 8 pt from
/// the row's end, 5 pt down, at least 12 pt after the words.
const ROW_FONT: Font = Font::sans(12.0, Font::REGULAR);
const ROW_GLYPH: f64 = 16.0;
const ROW_GLYPH_IN: f64 = 8.0;
const ROW_GLYPH_DOWN: f64 = 6.0;
const ROW_WORDS_IN: f64 = ROW_GLYPH_IN + ROW_GLYPH + 8.0;
const ROW_WORDS_DOWN: f64 = 6.0;
const DETAIL_GAP: f64 = 8.0;
/// The words and the shortcut key end 8 pt before the row's end.
const ROW_END: f64 = 8.0;
/// A detail with less room than this is left out.
const DETAIL_LEAST: f64 = 24.0;
/// A detail is the muted colour at 70%.
const DETAIL_OPACITY: f64 = 0.7;
const ROW_LINE: f64 = 16.0;
const ROW_KEY_DOWN: f64 = 5.0;
const ROW_KEY_GAP: f64 = 12.0;
/// Group heading: 10 px medium capitals, 0.5 pt tracking, muted colour at 50%. Its line top is
/// 17 pt above the group's first row and its text 8 pt in, over the rows' glyphs.
const HEADING_FONT: Font = Font::sans(10.0, Font::MEDIUM);
const HEADING_TRACKING: f64 = 0.5;
const HEADING_OPACITY: f64 = 0.5;
const HEADING_ABOVE: f64 = 4.0 + HEADING_HEIGHT - 1.0;
/// "No matches", centred 28 pt below the divider on a 16 px line.
const NO_MATCH_DOWN: f64 = 4.0 + 24.0;

/// A key name drawn on a small background.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyCap {
    pub frame: Place,
    pub words: Line,
}

/// A group heading, positioned by the top-left of its line, with letter tracking.
#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub font: Font,
    pub color: Token,
    pub opacity: f64,
    pub tracking: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PartsRow {
    pub id: String,
    /// The row's place among the palette's rows (`Palette::point`).
    pub index: usize,
    /// Highlight area and hit area.
    pub frame: Place,
    pub lit: bool,
    pub heading: Option<Heading>,
    /// The glyph before the title, drawn in the title's colour.
    pub glyph: Glyph,
    pub icon: Place,
    pub title: Line,
    /// The folder a file or session is in, after the title.
    pub detail: Option<Line>,
    pub key: Option<KeyCap>,
}

/// Frames for each part of the open palette, in window coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    pub panel: Place,
    /// Clip for the rows: the list's part of the panel, under the divider and inside the
    /// border. Only the rows that show in it are listed, and only there are they pressed.
    pub clip: Place,
    pub magnifier: Place,
    /// Frame for the search field.
    pub field: Place,
    pub escape: KeyCap,
    pub divider: Place,
    /// Message shown when nothing matches.
    pub empty: Option<Line>,
    pub rows: Vec<PartsRow>,
}

/// Whether a row at `frame`, under a heading when `headed`, shows in `clip`.
fn shows_in(frame: &Place, headed: bool, clip: &Place) -> bool {
    let top = frame.y - if headed { HEADING_ROOM } else { 0.0 };
    frame.max_y() > clip.y && top < clip.max_y()
}

fn place(frame: Rect) -> Place {
    Place::new(frame.x, frame.y, frame.width, frame.height)
}

/// A key cap for `name` with its top-left at (`x`, `y`).
fn key_cap(name: &str, x: f64, y: f64, width: f64) -> KeyCap {
    let frame = Place::new(x, y, width, KEY_HEIGHT);
    KeyCap {
        frame,
        words: Line {
            opacity: KEY_OPACITY,
            ..Line::new(
                name,
                x + KEY_PADDING,
                y + KEY_WORDS_DOWN,
                width,
                KEY_LINE,
                KEY_FONT,
                Token::MutedForeground,
            )
        },
    }
}

fn key_width(name: &str, measure: &mut Measure) -> f64 {
    measure(name, KEY_FONT) + 2.0 * KEY_PADDING
}

/// A row's title from `x` and its detail after it, in a row whose top is at `top`, both ending
/// by `right`: the title as wide as its words up to `right`, the detail in what is left, or
/// none when that is too little.
fn words(
    command: &Command,
    x: f64,
    top: f64,
    right: f64,
    color: Token,
    measure: &mut Measure,
) -> (Line, Option<Line>) {
    let y = top + ROW_WORDS_DOWN;
    let line = |text: &str, x: f64, width: f64, color| {
        Line::new(text, x, y, width, ROW_LINE, ROW_FONT, color)
    };
    if command.detail.is_empty() {
        return (line(&command.title, x, right - x, color), None);
    }
    let title_width = (measure(&command.title, ROW_FONT) + 1.0).min(right - x);
    let detail_x = x + title_width + DETAIL_GAP;
    let detail = (right - detail_x >= DETAIL_LEAST).then(|| Line {
        opacity: DETAIL_OPACITY,
        ..line(
            &command.detail,
            detail_x,
            right - detail_x,
            Token::MutedForeground,
        )
    });
    (line(&command.title, x, title_width, color), detail)
}

impl Palette {
    /// Row `index`'s parts from the last `layout`; none when it does not show in `clip`.
    fn row_parts(&self, index: usize, clip: &Place, measure: &mut Measure) -> Option<PartsRow> {
        let (frame, headed) = self.row_frame(index)?;
        let frame = place(frame);
        if !shows_in(&frame, headed, clip) {
            return None;
        }
        let command = &self.rows[index];
        let lit = index == self.active;
        let heading = headed.then(|| Heading {
            text: command.heading(),
            x: frame.x + ROW_GLYPH_IN,
            y: frame.y - HEADING_ABOVE,
            font: HEADING_FONT,
            color: Token::MutedForeground,
            opacity: HEADING_OPACITY,
            tracking: HEADING_TRACKING,
        });
        let mut right = frame.max_x() - ROW_END;
        let key = (!command.shortcut.is_empty()).then(|| {
            let width = key_width(&command.shortcut, measure);
            right -= width;
            let key = key_cap(&command.shortcut, right, frame.y + ROW_KEY_DOWN, width);
            right -= ROW_KEY_GAP;
            key
        });
        let color = if lit {
            Token::Foreground
        } else {
            Token::MutedForeground
        };
        let (title, detail) = words(
            command,
            frame.x + ROW_WORDS_IN,
            frame.y,
            right,
            color,
            measure,
        );
        Some(PartsRow {
            id: command.id.clone(),
            index,
            frame,
            lit,
            heading,
            glyph: command.glyph,
            icon: Place::new(
                frame.x + ROW_GLYPH_IN,
                frame.y + ROW_GLYPH_DOWN,
                ROW_GLYPH,
                ROW_GLYPH,
            ),
            title,
            detail,
            key,
        })
    }

    /// The palette's parts from the last `layout`, with text in `language`.
    pub fn parts(&self, language: &str, measure: &mut Measure) -> Parts {
        let no_match = strings::text(language, key::PALETTE_NO_MATCH);
        let panel = place(self.panel);
        let (inner_x, inner_y) = (panel.x + 1.0, panel.y + 1.0);
        let escape_width = key_width(ESCAPE_KEY, measure);
        let escape = key_cap(
            ESCAPE_KEY,
            panel.max_x() - 1.0 - KEY_END - escape_width,
            inner_y + KEY_DOWN,
            escape_width,
        );
        let field_x = inner_x + MAGNIFIER_IN + MAGNIFIER + FIELD_GAP;
        let field = Place::new(
            field_x,
            inner_y + FIELD_DOWN,
            escape.frame.x - FIELD_GAP - field_x,
            FIELD_LINE,
        );
        let empty = self.rows.is_empty().then(|| {
            let width = measure(no_match, ROW_FONT);
            Line::new(
                no_match,
                panel.mid_x() - width / 2.0,
                inner_y + SEARCH_HEIGHT + 1.0 + NO_MATCH_DOWN,
                width + 1.0,
                ROW_LINE,
                ROW_FONT,
                Token::MutedForeground,
            )
        });
        let clip = Place::new(
            inner_x,
            inner_y + LIST_TOP,
            panel.width - 2.0,
            panel.height - 2.0 - LIST_TOP,
        );
        let rows = (0..self.rows.len())
            .filter_map(|index| self.row_parts(index, &clip, measure))
            .collect();
        Parts {
            panel,
            clip,
            magnifier: Place::new(
                panel.x + MAGNIFIER_IN + 1.0,
                inner_y + MAGNIFIER_DOWN,
                MAGNIFIER,
                MAGNIFIER,
            ),
            field,
            escape,
            divider: Place::new(inner_x, inner_y + SEARCH_HEIGHT, panel.width - 2.0, 1.0),
            empty,
            rows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Command> {
        vec![
            Command::new(
                "a",
                "Open Folder",
                "Workspace",
                &["browse"],
                "",
                Glyph::FolderOpen,
            ),
            Command::new(
                "b",
                "Show or Hide Hidden Files",
                "Workspace",
                &["dot", "dotfiles"],
                "⌘⇧.",
                Glyph::Eye,
            ),
            Command::new(
                "c",
                "cloudflare:wrangler",
                "Navigation",
                &[],
                "",
                Glyph::Code,
            ),
        ]
    }

    fn ids(query: &str) -> Vec<String> {
        rank(&list(), query)
            .into_iter()
            .map(|command| command.id)
            .collect()
    }

    #[test]
    fn an_address_typed_in_search_opens_in_a_web_tab_first_and_words_do_not() {
        let mut palette = Palette::open(list());
        palette.search(" docs.rs/serde ");
        if crate::web::TABS {
            let first = palette.rows().first().expect("a web row");
            assert_eq!(web_of(&first.id), Some("https://docs.rs/serde"));
            assert_eq!(first.title, "docs.rs/serde");
            assert_eq!(first.glyph, Glyph::Globe);
        } else {
            assert!(palette.rows().iter().all(|row| web_of(&row.id).is_none()));
        }
        for words in ["rust", "settings", "file:///etc/hosts"] {
            palette.search(words);
            assert!(
                palette.rows().iter().all(|row| web_of(&row.id).is_none()),
                "{words} is no address"
            );
        }
    }

    /// A menu bar with the items the drive's commands have the keys of.
    fn keyed_bar() -> Vec<menus::Menu> {
        let hidden = menus::Entry::item("hidden-files", "").keys(menus::HIDDEN_FILES_KEYS);
        let start = menus::Entry::item(menus::START_TERMINAL_ENTRY, "");
        let start = start.keys(menus::START_TERMINAL_KEYS);
        vec![menus::Menu::new("", vec![hidden, start])]
    }

    #[test]
    fn a_commands_shortcut_reads_as_its_menu_items_keys() {
        let drive = drive_commands(&keyed_bar(), "en");
        assert_eq!(drive[0].shortcut, crate::menus::HIDDEN_FILES_KEYS.text());
        assert_eq!(
            crate::menus::palette_command(&drive[0].id),
            Some(crate::menus::BarCommand::ToggleHiddenFiles)
        );
    }

    #[test]
    fn starting_a_terminal_is_a_command_with_its_menu_items_key() {
        let drive = drive_commands(&keyed_bar(), "en");
        let start = drive.last().expect("the command");
        assert_eq!(start.title, "New session");
        assert_eq!(start.shortcut, crate::menus::START_TERMINAL_KEYS.text());
        assert_eq!(
            crate::menus::palette_command(&start.id),
            Some(crate::menus::BarCommand::StartTerminal)
        );
    }

    #[test]
    fn each_running_session_is_a_command_found_by_task_folder_agent_or_name() {
        use crate::sessions::Running;
        use crate::terminal::activity::Activity;
        let session =
            |id: &str, name: &str, folder: &str, doing: &str, agent: &str, activity| Running {
                id: id.to_owned(),
                name: name.to_owned(),
                folder: folder.to_owned(),
                doing: doing.to_owned(),
                agent: agent.to_owned(),
                question: String::new(),
                activity,
            };
        let running = [
            session("s", "Terminal", "Drive", "", "", Activity::Working),
            session(
                "o",
                "Outreach",
                "Sales / Q4 leads",
                "Draft the emails",
                "Claude Code",
                Activity::NeedsYou,
            ),
        ];
        assert!(session_commands(&[], "en").is_empty());
        let sessions = session_commands(&running, "en");
        // In the sessions list's order, each titled as its row, its folder after it.
        assert_eq!(
            sessions
                .iter()
                .map(|command| (
                    command.id.as_str(),
                    command.title.as_str(),
                    command.detail.as_str()
                ))
                .collect::<Vec<_>>(),
            [
                ("session:o", "Draft the emails", "Sales / Q4 leads"),
                ("session:s", "Terminal", "Drive"),
            ]
        );
        assert_eq!(sessions[0].heading(), "SESSIONS");
        assert_eq!(sessions[0].glyph, Glyph::TerminalWindow);
        assert_eq!(
            sessions[0].keywords,
            ["Claude Code", "Outreach", "Sales / Q4 leads"]
        );
        assert_eq!(sessions[1].keywords, ["Terminal", "Drive"]);
        assert_eq!(crate::menus::session_entry(&sessions[0].id), Some("o"));
        let mut offered = drive_commands(&keyed_bar(), "en");
        offered.extend(sessions);
        let found = |query: &str| -> Vec<String> {
            rank(&offered, query)
                .into_iter()
                .map(|command| command.id)
                .filter(|id| id.starts_with("session:"))
                .collect()
        };
        assert_eq!(found("emails"), ["session:o"], "by its task");
        assert_eq!(found("q4"), ["session:o"], "by its folder");
        assert_eq!(found("claude"), ["session:o"], "by its agent");
        assert_eq!(found("outr"), ["session:o"], "by its terminal's name");
        assert_eq!(found("drive"), ["session:s"]);
        // Opened with sessions offered, the palette heads them after the drive's commands.
        let mut palette = Palette::open(offered);
        palette.layout(1280.0, 800.0);
        assert_eq!(palette.rows().len(), 5);
        assert!(
            palette.row_frame(3).expect("row").1,
            "Sessions has a heading"
        );
        palette.search("emails");
        assert_eq!(
            palette.key(PaletteKey::Return),
            PaletteAnswer::Run("session:o".to_owned())
        );
    }

    #[test]
    fn a_menus_items_are_found_by_a_word_once_something_is_typed() {
        let bar = [menus::Menu::new(
            "Northroom",
            vec![
                menus::Entry::item("settings", "Settings…"),
                menus::Entry::item("connect-phone", "Connect Device…"),
            ],
        )];
        let mut palette = Palette::open(drive_commands(&keyed_bar(), "en"));
        palette.find_menus(menu_commands(&bar));
        assert_eq!(
            palette.rows().len(),
            3,
            "the list it opens with stays short"
        );
        for typed in ["connect", "device", "pair", "phone"] {
            palette.search(typed);
            assert_eq!(palette.rows()[0].title, "Connect Device…", "{typed}");
            assert_eq!(palette.rows()[0].heading(), "NORTHROOM");
        }
        assert_eq!(
            palette.key(PaletteKey::Return),
            PaletteAnswer::Run("menu:connect-phone".to_owned())
        );
        palette.search("cdv");
        assert!(palette.rows().is_empty(), "letters in order are no word");
        palette.find_files(files(&["Connections"]));
        palette.search("connect");
        let first = &palette.rows()[0].title;
        assert_eq!(first, "Connections", "the person's own is first");
    }

    #[test]
    fn the_keys_move_round_the_list_and_return_runs_the_lit_command() {
        let mut palette = Palette::open(list());
        assert_eq!((palette.rows().len(), palette.active()), (3, 0));
        assert_eq!(palette.key(PaletteKey::Up), PaletteAnswer::Redraw);
        assert_eq!(
            palette.active(),
            2,
            "up from the first goes round to the last"
        );
        palette.key(PaletteKey::Down);
        assert_eq!(palette.active(), 0);
        palette.key(PaletteKey::Down);
        assert_eq!(
            palette.key(PaletteKey::Return),
            PaletteAnswer::Run("b".to_owned())
        );
        assert_eq!(palette.key(PaletteKey::Escape), PaletteAnswer::Close);
        palette.search("zzz");
        assert_eq!(palette.key(PaletteKey::Down), PaletteAnswer::Redraw);
        assert_eq!(
            (palette.active(), palette.key(PaletteKey::Return)),
            (0, PaletteAnswer::Redraw),
            "nothing to run"
        );
        palette.search("");
        assert!(palette.point(2) && !palette.point(2) && !palette.point(7));
        assert_eq!(palette.active(), 2);
    }

    #[test]
    fn a_group_is_headed_in_capitals() {
        assert_eq!(drive_commands(&keyed_bar(), "en")[0].heading(), "WORKSPACE");
        assert_eq!(
            drive_commands(&keyed_bar(), "en")[0].title,
            "Show or Hide Hidden Files"
        );
        assert_eq!(placeholder("en"), "Search files, sessions and commands…");
    }

    #[test]
    fn the_palette_sits_18_percent_down_with_each_group_under_its_heading() {
        let mut palette = Palette::open(list());
        palette.layout(1280.0, 800.0);
        assert_eq!(
            palette.panel(),
            Rect {
                x: 416.0,
                y: 144.0,
                width: 448.0,
                height: 44.0 + 1.0 + 4.0 + 22.0 + 56.0 + 4.0 + 22.0 + 28.0 + 4.0 + 6.0
            }
        );
        let (first, heading) = palette.row_frame(0).expect("row");
        assert_eq!(
            (first, heading),
            (
                Rect {
                    x: 421.0,
                    y: 144.0 + 1.0 + 49.0 + 22.0,
                    width: 438.0,
                    height: 28.0
                },
                true
            )
        );
        assert!(
            !palette.row_frame(1).expect("row").1,
            "the second Workspace row has no heading"
        );
        let (third, heading) = palette.row_frame(2).expect("row");
        assert!(heading && third.y == 144.0 + 1.0 + 49.0 + 22.0 + 56.0 + 4.0 + 22.0);
        let parts = palette.parts("en", &mut |text, _| text.chars().count() as f64 * 7.0);
        // "Esc" is 21 pt plus 4 pt padding each side, 12 pt from the panel's end; the field ends
        // 8 pt before it.
        assert_eq!(
            parts.escape.frame,
            Place::new(864.0 - 1.0 - 12.0 - 29.0, 158.0, 29.0, 18.0)
        );
        assert_eq!(
            parts.escape.words,
            Line {
                opacity: 0.7,
                ..Line::new(
                    "Esc",
                    826.0,
                    160.0,
                    29.0,
                    14.0,
                    KEY_FONT,
                    Token::MutedForeground
                )
            }
        );
        assert_eq!(
            parts.field,
            Place::new(453.0, 157.0, 822.0 - 8.0 - 453.0, 20.0)
        );
        assert_eq!(
            (parts.magnifier, parts.divider),
            (
                Place::new(429.0, 159.0, 16.0, 16.0),
                Place::new(417.0, 189.0, 446.0, 1.0)
            )
        );
        assert_eq!(parts.empty, None);
        assert_eq!(
            parts.clip,
            Place::new(417.0, 190.0, 446.0, palette.panel().height - 2.0 - 45.0)
        );
        let first = &parts.rows[0];
        assert!(first.lit && first.key.is_none() && first.detail.is_none());
        // A 16 pt glyph 8 pt in, its title 8 pt after it.
        assert_eq!(
            (first.glyph, first.icon),
            (Glyph::FolderOpen, Place::new(429.0, 222.0, 16.0, 16.0))
        );
        assert_eq!(
            first
                .heading
                .as_ref()
                .map(|heading| (heading.text.as_str(), heading.x, heading.y)),
            Some(("WORKSPACE", 429.0, 216.0 - 17.0))
        );
        assert_eq!(
            first.title,
            Line::new(
                "Open Folder",
                453.0,
                222.0,
                859.0 - 8.0 - 453.0,
                16.0,
                ROW_FONT,
                Token::Foreground
            )
        );
        // "⌘⇧." is three characters: a 29 pt key 8 pt from the row's end, the title 12 pt before.
        let second = &parts.rows[1];
        assert_eq!(
            second.key.as_ref().map(|key| key.frame),
            Some(Place::new(859.0 - 8.0 - 29.0, 249.0, 29.0, 18.0))
        );
        assert_eq!(
            (
                second.heading.is_none(),
                second.title.frame.width,
                second.title.color
            ),
            (true, 822.0 - 12.0 - 453.0, Token::MutedForeground)
        );
        palette.search("zzz");
        palette.layout(1280.0, 800.0);
        let parts = palette.parts("en", &mut |text, _| text.chars().count() as f64 * 7.0);
        // "No matches" is 10 characters, centred 28 pt below the divider.
        assert_eq!(
            parts.empty,
            Some(Line::new(
                "No matches",
                640.0 - 35.0,
                144.0 + 1.0 + 45.0 + 28.0,
                71.0,
                16.0,
                ROW_FONT,
                Token::MutedForeground
            ))
        );
        assert!(parts.rows.is_empty());
        palette.layout(300.0, 800.0);
        assert_eq!(
            (palette.panel().width, palette.panel().height),
            (268.0, 49.0 + 64.0 + 6.0)
        );
        assert_eq!(palette.row_frame(0), None);
    }

    #[test]
    fn ranks_commands_by_how_closely_the_query_matches() {
        assert_eq!(
            ids(""),
            ["a", "b", "c"],
            "an empty query lists everything in order"
        );
        assert_eq!(
            score_text("Show or Hide Hidden Files", "show or hide hidden files"),
            1000
        );
        assert_eq!(score_text("Show or Hide Hidden Files", "show"), 800);
        assert_eq!(score_text("Show or Hide Hidden Files", "hid"), 600);
        assert_eq!(
            score_text("cloudflare:wrangler", "wran"),
            600,
            "a colon starts a word"
        );
        assert_eq!(score_text("Show or Hide Hidden Files", "den fi"), 400);
        assert_eq!(
            score_text("Show or Hide Hidden Files", "shf"),
            40 - 18,
            "18 letters skipped"
        );
        assert_eq!(ids("dot"), ["b"], "a keyword finds what its title does not");
        assert_eq!(score(&list()[1], "otf"), 200, "inside a keyword");
        assert_eq!(
            ids("o"),
            ["a", "b", "c"],
            "a prefix, then a word start, then anywhere"
        );
        assert_eq!(
            ids("w"),
            ["c", "b", "a"],
            "a word start, a letter inside a word, then a keyword"
        );
        assert!(ids("zzz").is_empty());
    }

    fn files(paths: &[&str]) -> Files {
        let found = paths
            .iter()
            .map(|path| files::found_by_name(path))
            .collect();
        Files::new(
            files::Walk::of(found),
            PathBuf::from("/drive"),
            crate::settings::icons::Icons::default(),
            "Files",
        )
    }

    fn titles(palette: &Palette) -> Vec<(String, String)> {
        palette
            .rows()
            .iter()
            .map(|row| (row.heading(), row.title.clone()))
            .collect()
    }

    #[test]
    fn files_and_folders_are_found_once_something_is_typed() {
        let mut palette = Palette::open(list());
        palette.find_files(files(&[
            "Ideas/Business-Plans.html",
            "Rust Short Film",
            "Rust Short Film/Series Plan.md",
            "Garage/Website Plans",
        ]));
        assert_eq!(palette.rows().len(), 3, "no file until something is typed");
        palette.search("plan");
        let rows = palette.rows();
        assert_eq!(
            titles(&palette),
            [
                ("FILES".to_owned(), "Website Plans".to_owned()),
                ("FILES".to_owned(), "Business-Plans.html".to_owned()),
                ("FILES".to_owned(), "Series Plan".to_owned()),
            ],
            "a page is titled as its tree row is, without its .md"
        );
        assert_eq!(
            (rows[0].glyph, rows[0].detail.as_str()),
            (Glyph::Folder, "Garage")
        );
        assert_eq!(
            (rows[1].glyph, rows[1].detail.as_str()),
            (Glyph::FileCode, "Ideas")
        );
        assert_eq!(rows[2].glyph, Glyph::FileText);
        assert_eq!(
            file_of(&rows[2].id),
            Some(Path::new("/drive/Rust Short Film/Series Plan.md"))
        );
        assert_eq!(file_of("session:o"), None);
        let picked = Path::new("/drive").join("Garage/Website Plans");
        assert_eq!(
            palette.key(PaletteKey::Return),
            PaletteAnswer::Run(format!("file:{}", picked.display()))
        );
    }

    #[test]
    fn each_group_is_listed_once_in_the_order_of_its_best_match() {
        let mut palette = Palette::open(list());
        palette.find_files(files(&["Notes/Hidden Files.md", "Folders.md"]));
        // "Folders" begins with "fold" (800) and "Open Folder" has it at a word start (600):
        // each group's rows stay together under one heading, the best match's group first.
        palette.search("fold");
        assert_eq!(
            titles(&palette),
            [
                ("FILES".to_owned(), "Folders".to_owned()),
                ("WORKSPACE".to_owned(), "Open Folder".to_owned()),
            ]
        );
        // Both have "files" at a word start (600).
        palette.search("files");
        assert_eq!(
            titles(&palette),
            [
                (
                    "WORKSPACE".to_owned(),
                    "Show or Hide Hidden Files".to_owned()
                ),
                ("FILES".to_owned(), "Hidden Files".to_owned()),
            ],
            "on a tie the offered commands come first"
        );
    }

    #[test]
    fn files_that_arrive_later_are_ranked_in_and_the_selection_stays() {
        let mut palette = Palette::open(list());
        palette.find_files(files(&["Ideas/Plan.md"]));
        assert!(!palette.refresh(), "nothing new");
        palette.search("plan");
        palette.key(PaletteKey::Down);
        assert_eq!(palette.active(), 0, "one row: Down goes round to it");
        let more = files::Walk::of(vec![
            files::found_by_name("Plan.md"),
            files::found_by_name("Ideas/Plan.md"),
        ]);
        palette.files.as_mut().expect("files").walk = more;
        assert!(palette.refresh());
        assert_eq!(
            palette
                .rows()
                .iter()
                .map(|row| row.detail.as_str())
                .collect::<Vec<_>>(),
            ["", "Ideas"],
            "fewer folders down first on a tie"
        );
        assert_eq!(palette.active(), 1, "still the file that was selected");
        assert!(!palette.refresh());
    }

    #[test]
    fn the_list_scrolls_to_keep_the_selected_row_in_view() {
        let paths: Vec<String> = (0..30)
            .map(|index| format!("Data/plan {index:02}.md"))
            .collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let mut palette = Palette::open(list());
        palette.find_files(files(&paths));
        palette.search("plan");
        palette.layout(1280.0, 800.0);
        // The list shows 320 pt of 30 rows under one heading.
        assert_eq!(palette.panel().height, 45.0 + 320.0 + 2.0);
        let measure = &mut |text: &str, _| text.chars().count() as f64 * 7.0;
        let shown = palette.parts("en", measure).rows;
        assert_eq!(
            shown.iter().map(|row| row.index).collect::<Vec<_>>(),
            (0..11).collect::<Vec<_>>(),
            "only the rows that show are listed"
        );
        for _ in 0..12 {
            palette.key(PaletteKey::Down);
        }
        palette.layout(1280.0, 800.0);
        let (lit, _) = palette.row_frame(12).expect("row 12");
        let shown = palette.parts("en", measure).clip;
        assert_eq!(
            lit.y + lit.height + 4.0,
            shown.max_y(),
            "scrolled just far enough to show it 4 pt above the bottom"
        );
        palette.key(PaletteKey::Up);
        palette.layout(1280.0, 800.0);
        assert_eq!(
            palette.row_frame(12).expect("row 12").0,
            lit,
            "no scroll to show row 11"
        );
        // Up from the first row goes round to the last, and the list to its end; Down from
        // there comes back to the top, with the heading.
        let mut palette = Palette::open(list());
        palette.find_files(files(&paths));
        palette.search("plan");
        palette.layout(1280.0, 800.0);
        palette.key(PaletteKey::Up);
        palette.layout(1280.0, 800.0);
        assert_eq!(palette.scroll, palette.most_scroll - 4.0);
        palette.key(PaletteKey::Down);
        palette.layout(1280.0, 800.0);
        assert_eq!(palette.scroll, 0.0);
        // The wheel scrolls within the ends; a search goes back to the top.
        assert!(palette.scroll_by(50.0) && palette.scroll == 50.0);
        assert!(palette.scroll_by(10_000.0) && palette.scroll == palette.most_scroll);
        assert!(!palette.scroll_by(1.0));
        palette.search("plan 0");
        assert_eq!(palette.scroll, 0.0);
    }

    #[test]
    fn a_files_folder_shows_after_its_title_when_there_is_room() {
        let mut palette = Palette::open(Vec::new());
        palette.find_files(files(&[
            "Garage Clean Out Business/Website/Website Plan.md",
        ]));
        palette.search("website plan");
        palette.layout(1280.0, 800.0);
        let measure = &mut |text: &str, _| text.chars().count() as f64 * 7.0;
        let row = palette.parts("en", measure).rows.remove(0);
        // "Website Plan" is 12 characters: 84 pt and 1 more, then the folder 8 pt after it to
        // the row's end, fainter.
        assert_eq!(row.title.frame, Place::new(453.0, 222.0, 85.0, 16.0));
        assert_eq!(
            row.detail,
            Some(Line {
                opacity: 0.7,
                ..Line::new(
                    "Garage Clean Out Business/Website",
                    546.0,
                    222.0,
                    851.0 - 546.0,
                    16.0,
                    ROW_FONT,
                    Token::MutedForeground
                )
            })
        );
        // In a narrow window the title takes the room and the folder is left out.
        palette.layout(160.0, 800.0);
        let row = palette.parts("en", measure).rows.remove(0);
        assert!(row.detail.is_none());
    }

    #[test]
    fn until_the_person_moves_the_selection_the_best_match_stays_selected() {
        let mut palette = Palette::open(Vec::new());
        palette.find_files(files(&["Notes/Website plan.md"]));
        palette.search("plan");
        assert_eq!(palette.rows()[palette.active()].title, "Website plan");
        palette.files.as_mut().expect("files").walk = files::Walk::of(vec![
            files::found_by_name("Notes/Website plan.md"),
            files::found_by_name("Plan.md"),
        ]);
        assert!(palette.refresh());
        assert_eq!(
            (palette.active(), palette.rows()[0].title.as_str()),
            (0, "Plan"),
            "a better match that arrives later is selected, at the top"
        );
    }
}
