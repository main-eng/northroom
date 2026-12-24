//! A widget is a second, small view of a live HTML file, on Home. Pinning does not open a tab,
//! select the file or move it. Like tabs, the pins are kept by path.

use super::{Columns, Workspace};
use crate::drive::history::HISTORY_DEPTH;
use crate::window::widgets::{self, Background, Cells, LIMIT, PAGES};
use crate::workspace::is_html;
use serde::{de::DeserializeOwned, Deserialize, Deserializer};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetAction {
    Pin,
    Remove,
    Full,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Widget {
    #[serde(skip)]
    pub id: String,
    pub path: PathBuf,
    /// Where it is on Home's grid. One kept before there were places, or whose place can't be
    /// read, has none, and is given one (`restore_pages`).
    #[serde(default, deserialize_with = "read_cells")]
    pub cells: Cells,
    /// What it stands on, kept only when it is not the theme's.
    #[serde(
        default,
        skip_serializing_if = "Background::is_theme",
        deserialize_with = "read_background"
    )]
    pub background: Background,
}

/// How the widgets are to be arranged, each part as it is when `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    /// Pins by their ids, each with the cells it is to have.
    pub widgets: Vec<(String, Cells)>,
    /// Pins by their ids, each with what it is to stand on.
    pub backgrounds: Vec<(String, Background)>,
    pub space: Option<u16>,
    pub hidden: Option<bool>,
}

/// The widgets as they were at one time: what ⌘Z on Home goes back to.
#[derive(Clone)]
struct Arranged {
    pages: Vec<Widget>,
    space: u16,
    /// The page of Home in sight, so that going back shows what it changes.
    page: u16,
}

impl Arranged {
    /// Whether the same widgets are at the same places, on the same backgrounds, in both. Files
    /// may have been renamed.
    fn is_like(&self, other: &Self) -> bool {
        let same = |(one, other): (&Widget, &Widget)| {
            one.id == other.id && one.cells == other.cells && one.background == other.background
        };
        self.space == other.space
            && self.pages.len() == other.pages.len()
            && self.pages.iter().zip(&other.pages).all(same)
    }
}

/// How the widgets were before each change to them, and before each that was taken back, the
/// newest last. Not kept: it begins empty when the app opens, as the drive's history does.
#[derive(Default)]
pub(super) struct Past {
    done: Vec<Arranged>,
    undone: Vec<Arranged>,
}

#[derive(Clone, Copy)]
enum Way {
    Undo,
    Redo,
}

impl Past {
    fn stack(&mut self, way: Way) -> &mut Vec<Arranged> {
        match way {
            Way::Undo => &mut self.done,
            Way::Redo => &mut self.undone,
        }
    }

    fn push(&mut self, way: Way, arranged: Arranged) {
        let stack = self.stack(way);
        stack.push(arranged);
        if stack.len() > HISTORY_DEPTH {
            stack.remove(0);
        }
    }
}

fn read_cells<'de, D: Deserializer<'de>>(source: D) -> Result<Cells, D::Error> {
    let kept = serde_json::Value::deserialize(source)?;
    Ok(serde_json::from_value(kept).unwrap_or_default())
}

fn read_background<'de, D: Deserializer<'de>>(source: D) -> Result<Background, D::Error> {
    let kept = serde_json::Value::deserialize(source)?;
    Ok(serde_json::from_value(kept).unwrap_or_default())
}

fn read_space<'de, D: Deserializer<'de>>(source: D) -> Result<Option<u16>, D::Error> {
    let kept = serde_json::Value::deserialize(source)?;
    Ok(serde_json::from_value(kept).ok())
}

/// Read entries independently. A bad pin cannot cost the person the other pins beside it
/// or the rest of the drive's view choices.
pub(super) fn read_entries<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    source: D,
) -> Result<Vec<T>, D::Error> {
    let serde_json::Value::Array(entries) = serde_json::Value::deserialize(source)? else {
        return Ok(Vec::new());
    };
    Ok(entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect())
}

/// Read the pins leniently. Pins that cannot be read cannot cost the person the rest of the
/// drive's view choices.
pub(super) fn read_dock<'de, D: Deserializer<'de>>(
    source: D,
) -> Result<Option<KeptDock>, D::Error> {
    let kept = serde_json::Value::deserialize(source)?;
    Ok(serde_json::from_value(kept).ok())
}

impl Widget {
    fn resolve(workspace: &mut Workspace, id: &str) -> Option<Self> {
        let path = workspace.path_of(id).ok()?;
        if !is_html(&path) || !std::fs::symlink_metadata(&path).ok()?.is_file() {
            return None;
        }
        Some(Self {
            id: id.to_owned(),
            path,
            cells: Cells::default(),
            background: Background::default(),
        })
    }

    fn restore(workspace: &mut Workspace, path: &Path) -> Option<Self> {
        if !path.starts_with(workspace.root()) || !is_html(path) {
            return None;
        }
        let id = workspace.id_at(path).ok()?;
        Self::resolve(workspace, &id).filter(|widget| widget.path == path)
    }

    /// The pin at its place, on its background, with its file as that is now; `None` once the file is gone or would
    /// not open as a page.
    fn again(self, workspace: &mut Workspace) -> Option<Self> {
        match Self::resolve(workspace, &self.id) {
            Some(now) => Some(Self {
                cells: self.cells,
                background: self.background,
                ..now
            }),
            None => temporarily_unavailable(&self.path).then_some(self),
        }
    }
}

pub(super) struct Dock {
    hidden: bool,
    /// The person is moving and sizing them by hand. Not kept: the app opens with them at rest.
    editing: bool,
    /// The points between two of them.
    space: u16,
    /// The page of Home in sight. Not kept: the app opens with the first.
    page: u16,
    pages: Vec<Widget>,
}

/// How Home is laid out, as it is kept, and as another computer that shows the drive is told
/// (`look`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptDock {
    #[serde(default)]
    pub hidden: bool,
    #[serde(default, deserialize_with = "read_space")]
    pub space: Option<u16>,
    #[serde(deserialize_with = "read_entries")]
    pub pages: Vec<Widget>,
}

impl Dock {
    /// One with nothing pinned yet.
    fn new() -> Self {
        Self {
            hidden: false,
            editing: false,
            space: widgets::SPACE,
            page: 0,
            pages: Vec::new(),
        }
    }

    fn places(&self) -> Vec<Cells> {
        self.pages.iter().map(|page| page.cells).collect()
    }

    /// Gives each page its cells of `places`, which has one for each.
    fn put(&mut self, places: &[Cells]) {
        for (page, cells) in self.pages.iter_mut().zip(places) {
            page.cells = *cells;
        }
        self.close_up();
    }

    /// Leaves no page of Home empty between two others, and one that is there in sight.
    fn close_up(&mut self) {
        let (places, page) = widgets::close_up(&self.places(), self.page);
        for (widget, cells) in self.pages.iter_mut().zip(places) {
            widget.cells = cells;
        }
        self.page = page.min(self.page_count().saturating_sub(1));
    }

    /// How many pages Home has. While the widgets are moved there is an empty one after them, to
    /// take one to.
    fn page_count(&self) -> u16 {
        let pages = widgets::pages(&self.places());
        (pages + u16::from(self.editing)).min(PAGES)
    }
}

impl Columns {
    fn dock(&self) -> Option<&Dock> {
        self.dock.as_ref()
    }

    fn dock_mut(&mut self) -> Option<&mut Dock> {
        self.dock.as_mut()
    }

    /// Whether Home shows widgets.
    pub fn widgets_show(&self) -> bool {
        self.dock().is_some_and(|dock| !dock.hidden)
    }

    /// Whether the widgets are hidden; `None` with nothing pinned.
    pub fn widgets_hidden(&self) -> Option<bool> {
        self.dock().map(|dock| dock.hidden)
    }

    pub fn toggle_widgets(&mut self) {
        let Some(dock) = self.dock_mut() else { return };
        dock.hidden = !dock.hidden;
        dock.editing = false;
        dock.close_up();
        if !dock.hidden {
            self.refresh_widgets();
        }
        self.widgets_changed();
    }

    /// Whether the widgets are being moved and sized by hand.
    pub fn widgets_edited(&self) -> bool {
        self.dock().is_some_and(|dock| dock.editing)
    }

    /// Starts moving and sizing the widgets by hand, on Home with them in sight, or ends it.
    pub fn edit_widgets(&mut self, on: bool) {
        if self.widgets_edited() == on || self.dock.is_none() {
            return;
        }
        if on {
            self.open_home();
            if self.widgets_hidden() == Some(true) {
                self.toggle_widgets();
            }
        }
        if let Some(dock) = self.dock_mut() {
            dock.editing = on;
            dock.close_up();
        }
        self.revision += 1;
    }

    /// The page of Home in sight, the first being 0, and how many there are.
    pub fn widget_page(&self) -> (u16, u16) {
        self.dock()
            .map_or((0, 0), |dock| (dock.page, dock.page_count()))
    }

    /// Brings `page` of Home in sight, or the last when there are fewer.
    pub fn turn_widgets(&mut self, page: u16) {
        let Some(dock) = self.dock_mut() else { return };
        let page = page.min(dock.page_count().saturating_sub(1));
        if std::mem::replace(&mut dock.page, page) != page {
            self.revision += 1;
        }
    }

    fn widgets_changed(&mut self) {
        self.revision += 1;
        self.keep_choices();
        self.look_changed();
    }

    /// Lays Home out as `kept` says, as one change, which can be taken back.
    pub(super) fn lay_widgets(&mut self, kept: KeptDock) {
        let before = self.arranged();
        self.put_widgets(kept);
        self.widgets_rearranged(before);
    }

    /// Puts the widgets where `kept` says. The page in sight stays, as far as there is one.
    pub(super) fn put_widgets(&mut self, kept: KeptDock) {
        let (page, editing) = (self.widget_page().0, self.widgets_edited());
        self.dock = None;
        self.restore_widgets(Some(kept));
        if let Some(dock) = self.dock_mut() {
            (dock.page, dock.editing) = (page, editing);
            dock.close_up();
        }
    }

    fn arranged(&self) -> Arranged {
        Arranged {
            pages: self.widgets().to_vec(),
            space: self.widget_space(),
            page: self.widget_page().0,
        }
    }

    /// Ends a change to the widgets, which were as `before` says: it can be taken back. One that
    /// left them where they were is none.
    fn widgets_rearranged(&mut self, before: Arranged) {
        if !before.is_like(&self.arranged()) {
            self.widgets_past.undone.clear();
            self.widgets_past.push(Way::Undo, before);
        }
        self.widgets_changed();
    }

    /// Whether ⌘Z and ⇧⌘Z have a change to the widgets to take back and to make again. Only on
    /// Home with them in sight: nothing changes unseen.
    pub fn widgets_undoable(&self) -> (bool, bool) {
        let seen = self.at_home && self.widgets_hidden() != Some(true);
        let Past { done, undone } = &self.widgets_past;
        (seen && !done.is_empty(), seen && !undone.is_empty())
    }

    /// Takes the newest change to the widgets back, whoever made it: one taken off is where it
    /// was, at the size it had.
    pub fn undo_widgets(&mut self) {
        if self.widgets_undoable().0 {
            self.step_widgets(Way::Undo, Way::Redo);
        }
    }

    /// Makes the change to the widgets last taken back again.
    pub fn redo_widgets(&mut self) {
        if self.widgets_undoable().1 {
            self.step_widgets(Way::Redo, Way::Undo);
        }
    }

    /// Goes one change `way`, which can then be gone `back`. One that changes nothing now, since
    /// its file has gone, is passed over.
    fn step_widgets(&mut self, way: Way, back: Way) {
        let now = self.arranged();
        while let Some(to) = self.widgets_past.stack(way).pop() {
            self.arrange_as(to);
            if !now.is_like(&self.arranged()) {
                self.widgets_past.push(back, now);
                break;
            }
        }
        self.widgets_changed();
    }

    fn arrange_as(&mut self, to: Arranged) {
        let kept = to.pages.into_iter();
        let pages: Vec<Widget> = kept
            .filter_map(|page| page.again(&mut self.workspace))
            .collect();
        if pages.is_empty() {
            self.dock = None;
            return;
        }
        let dock = self.dock.get_or_insert_with(Dock::new);
        dock.pages = pages;
        dock.space = to.space;
        dock.page = to.page;
        dock.close_up();
    }

    /// Gives the widgets that are named the cells they come with. Nothing is changed when two
    /// would overlap.
    pub fn place_widgets(&mut self, places: &[(String, Cells)]) -> bool {
        self.arrange_widgets(Arrangement {
            widgets: places.to_vec(),
            ..Arrangement::default()
        })
    }

    /// The points between two widgets.
    pub fn widget_space(&self) -> u16 {
        self.dock().map_or(widgets::SPACE, |dock| dock.space)
    }

    /// Puts a widget at `cells`, the others making way. Whether there was room.
    pub fn put_widget(&mut self, id: &str, cells: Cells) -> bool {
        let before = self.arranged();
        let Some(dock) = self.dock_mut() else {
            return false;
        };
        let Some(at) = dock.pages.iter().position(|page| page.id == id) else {
            return false;
        };
        let now = widgets::make_way(&dock.places(), at, cells, widgets::Change::Moved);
        let Some(now) = now else { return false };
        dock.put(&now);
        self.widgets_rearranged(before);
        true
    }

    /// Arranges the widgets as `to` says, all of it or, when that is no arrangement of the pins
    /// there are, none of it.
    pub fn arrange_widgets(&mut self, to: Arrangement) -> bool {
        let before = self.arranged();
        let Some(dock) = self.dock.as_mut() else {
            return false;
        };
        let Some(places) = rearranged(&dock.pages, &to.widgets) else {
            return false;
        };
        let pinned = |id: &String| dock.pages.iter().any(|page| page.id == *id);
        if !to.backgrounds.iter().all(|(id, _)| pinned(id)) {
            return false;
        }
        for (id, background) in to.backgrounds {
            if let Some(page) = dock.pages.iter_mut().find(|page| page.id == id) {
                page.background = background;
            }
        }
        dock.put(&places);
        dock.space = to.space.unwrap_or(dock.space).min(widgets::MOST_SPACE);
        let shows = dock.hidden && to.hidden == Some(false);
        dock.hidden = to.hidden.unwrap_or(dock.hidden);
        if shows {
            self.refresh_widgets();
        }
        self.widgets_rearranged(before);
        true
    }

    pub(crate) fn tab_widget(&mut self, tab: usize) -> Option<(String, WidgetAction)> {
        let id = self.tab_file(tab)?.id.clone();
        let action = self.widget_action(&id)?;
        Some((id, action))
    }

    /// The menu bar is rebuilt often. Use only the open file's known kind and path here.
    /// The command checks the file on disk before opening a web view.
    pub(crate) fn open_widget_action(&self) -> Option<WidgetAction> {
        let file = self.opened()?;
        if file.kind != crate::workspace::EntryKind::File {
            return None;
        }
        self.offer_widget(&file.id)
    }

    pub(crate) fn change_open_widget(&mut self, action: WidgetAction) {
        if let Some(id) = self.opened().map(|file| file.id.clone()) {
            self.change_widget(&id, action);
        }
    }

    /// Follow the same file id through a rename. A deleted file or a replacement that
    /// would no longer open as HTML must not leave a web view running.
    pub(super) fn refresh_widgets(&mut self) -> bool {
        let mut changed = false;
        if let Some(dock) = &mut self.dock {
            dock.pages.retain_mut(|page| {
                let Some(now) = Widget::resolve(&mut self.workspace, &page.id) else {
                    if temporarily_unavailable(&page.path) {
                        return true;
                    }
                    changed = true;
                    return false;
                };
                if page.path != now.path {
                    page.path = now.path;
                    changed = true;
                }
                true
            });
            dock.close_up();
        }
        self.dock = self.dock.take().filter(|dock| !dock.pages.is_empty());
        changed
    }

    pub fn widgets(&self) -> &[Widget] {
        self.dock().map_or(&[], |dock| &dock.pages)
    }

    fn offer_widget(&self, id: &str) -> Option<WidgetAction> {
        if self.widgets().iter().any(|page| page.id == id) {
            return Some(WidgetAction::Remove);
        }
        if !is_html(self.workspace.listed_path(id)?) {
            return None;
        }
        Some(if self.widgets().len() >= LIMIT * usize::from(PAGES) {
            WidgetAction::Full
        } else {
            WidgetAction::Pin
        })
    }

    pub fn widget_action(&mut self, id: &str) -> Option<WidgetAction> {
        let action = self.offer_widget(id)?;
        if action != WidgetAction::Remove {
            Widget::resolve(&mut self.workspace, id)?;
        }
        Some(action)
    }

    pub fn change_widget(&mut self, id: &str, action: WidgetAction) {
        let before = self.arranged();
        match action {
            WidgetAction::Pin => {
                self.pin_widget(id, None);
                return;
            }
            WidgetAction::Remove => {
                let Some(dock) = self.dock_mut() else { return };
                dock.pages.retain(|page| page.id != id);
                dock.close_up();
                self.dock = self.dock.take().filter(|dock| !dock.pages.is_empty());
            }
            WidgetAction::Full => return,
        }
        self.widgets_rearranged(before);
    }

    /// Pins the page `id`, at `place` when one is given, those in it making way, and brings its
    /// page of Home in sight. Whether it is pinned there: with no room for it there it is pinned
    /// where one is without a place.
    pub fn pin_widget(&mut self, id: &str, place: Option<Cells>) -> bool {
        if self.offer_widget(id) != Some(WidgetAction::Pin) {
            return false;
        }
        let Some(page) = Widget::resolve(&mut self.workspace, id) else {
            return false;
        };
        let before = self.arranged();
        let dock = self.dock.get_or_insert_with(Dock::new);
        dock.hidden = false;
        let places = dock.places();
        let there = place.map(|place| {
            let with = [&places[..], &[place]].concat();
            let now = widgets::make_way(&with, places.len(), place, widgets::Change::Sized);
            now.filter(|now| widgets::stand_apart(now))
        });
        let put = !matches!(there, Some(None));
        let now = there.flatten();
        let Some(now) = now.or_else(|| widgets::with_one_more(&places, dock.page)) else {
            return false;
        };
        dock.pages.push(page);
        dock.page = now.last().map_or(0, |cells| cells.page);
        dock.put(&now);
        self.widgets_rearranged(before);
        put
    }

    pub(super) fn restore_widgets(&mut self, kept: Option<KeptDock>) {
        let Some(saved) = kept else { return };
        let pages = restore_pages(&mut self.workspace, saved.pages);
        if !pages.is_empty() {
            self.dock = Some(Dock {
                hidden: saved.hidden,
                editing: false,
                space: saved
                    .space
                    .unwrap_or(widgets::SPACE)
                    .min(widgets::MOST_SPACE),
                page: 0,
                pages,
            });
        }
    }

    pub(super) fn kept_widgets(&self) -> Option<KeptDock> {
        self.dock.as_ref().map(|dock| KeptDock {
            hidden: dock.hidden,
            space: Some(dock.space),
            pages: dock.pages.clone(),
        })
    }
}

/// A permission or I/O error is not proof that a pin is gone. Retry on the next refresh.
fn temporarily_unavailable(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("widget\twill retry {}: {error}", path.display());
            true
        }
        _ => false,
    }
}

/// The cells of `pages` once those named in `to` have the ones they come with; `None` unless
/// each names a pin and no two overlap.
fn rearranged(pages: &[Widget], to: &[(String, Cells)]) -> Option<Vec<Cells>> {
    let mut places: Vec<Cells> = pages.iter().map(|page| page.cells).collect();
    for (id, cells) in to {
        places[pages.iter().position(|page| page.id == *id)?] = *cells;
    }
    widgets::stand_apart(&places).then_some(places)
}

fn restore_pages(workspace: &mut Workspace, kept: Vec<Widget>) -> Vec<Widget> {
    let mut pages = Vec::new();
    for saved in kept {
        if pages.len() == LIMIT * usize::from(PAGES) {
            break;
        }
        let Some(mut page) = Widget::restore(workspace, &saved.path) else {
            continue;
        };
        page.cells = saved.cells;
        page.background = saved.background;
        if !pages.iter().any(|other: &Widget| other.id == page.id) {
            pages.push(page);
        }
    }
    give_places(&mut pages);
    pages
}

/// Gives those of `pages` a place that have none they can keep. With none that has one, as many
/// as a page can have share it evenly.
fn give_places(pages: &mut [Widget]) {
    if pages.len() <= LIMIT && pages.iter().all(|page| !page.cells.can_be()) {
        let places = widgets::evenly(pages.len());
        for (page, cells) in pages.iter_mut().zip(places) {
            page.cells = cells;
        }
        return;
    }
    let (mut order, mut without) = (Vec::new(), Vec::new());
    let mut had: Vec<Cells> = Vec::new();
    for (at, page) in pages.iter().enumerate() {
        had.push(page.cells);
        if widgets::stand_apart(&had) {
            order.push(at);
        } else {
            had.pop();
            without.push(at);
        }
    }
    // There is room: no more are restored than the pages can have.
    for at in without {
        had = widgets::with_one_more(&had, 0).unwrap_or(had);
        order.push(at);
    }
    let (had, _) = widgets::close_up(&had, 0);
    for (at, cells) in order.into_iter().zip(had) {
        pages[at].cells = cells;
    }
}
