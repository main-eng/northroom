//! A widget is a second, narrow view of a live HTML file. Pinning does not open a tab,
//! select the file or move it. Like tabs, the pins are kept by path.

use super::{Columns, Workspace};
use crate::window::widgets::{DockSize, Side, LIMIT};
use crate::workspace::is_html;
use serde::{de::DeserializeOwned, Deserialize, Deserializer};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetAction {
    Pin,
    Remove,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resize {
    Drag,
    Release,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Widget {
    #[serde(skip)]
    pub id: String,
    pub path: PathBuf,
    #[serde(default = "equal")]
    pub weight: f64,
}

/// How the stack is to be arranged, each part as it is when `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    /// Every pin by its id, from the top down, with the weight of those that get another.
    pub stack: Option<Vec<(String, Option<f64>)>>,
    pub side: Option<Side>,
    pub width: Option<f64>,
    pub hidden: Option<bool>,
}

fn equal() -> f64 {
    1.0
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
            weight: equal(),
        })
    }

    fn restore(workspace: &mut Workspace, path: &Path) -> Option<Self> {
        if !path.starts_with(workspace.root()) || !is_html(path) {
            return None;
        }
        let id = workspace.id_at(path).ok()?;
        Self::resolve(workspace, &id).filter(|widget| widget.path == path)
    }
}

pub(super) struct Dock {
    size: DockSize,
    hidden: bool,
    pages: Vec<Widget>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct KeptDock {
    #[serde(default)]
    size: DockSize,
    #[serde(default)]
    hidden: bool,
    #[serde(deserialize_with = "read_entries")]
    pages: Vec<Widget>,
}

impl Columns {
    fn dock(&self) -> Option<&Dock> {
        self.dock.as_ref()
    }

    fn dock_mut(&mut self) -> Option<&mut Dock> {
        self.dock.as_mut()
    }

    pub fn widget_size(&self) -> Option<DockSize> {
        self.dock()
            .filter(|dock| !dock.hidden)
            .map(|dock| dock.size)
    }

    /// The stack's size and whether it is hidden; `None` with nothing pinned.
    pub fn widget_dock(&self) -> Option<(DockSize, bool)> {
        self.dock().map(|dock| (dock.size, dock.hidden))
    }

    pub fn widgets_hidden(&self) -> Option<bool> {
        self.dock().map(|dock| dock.hidden)
    }

    pub fn toggle_widgets(&mut self) {
        let Some(dock) = self.dock_mut() else { return };
        dock.hidden = !dock.hidden;
        if !dock.hidden {
            self.refresh_widgets();
        }
        self.widgets_changed();
    }

    fn widgets_changed(&mut self) {
        self.revision += 1;
        self.keep_choices();
    }

    /// The window reads the current width every frame. Write only on release.
    pub fn resize_widgets(&mut self, width: f64, resize: Resize) {
        let Some(dock) = self.dock_mut() else { return };
        if width.is_finite() {
            dock.size.width = width;
        }
        if resize == Resize::Release {
            self.keep_choices();
        }
    }

    pub fn divide_widgets(&mut self, weights: &[f64]) {
        let Some(dock) = self.dock_mut() else { return };
        if weights.len() != dock.pages.len() || !weights.iter().all(|w| valid_weight(*w)) {
            return;
        }
        for (page, weight) in dock.pages.iter_mut().zip(weights) {
            page.weight = *weight;
        }
        self.widgets_changed();
    }

    pub fn move_widget(&mut self, id: &str, to: usize, side: Side) {
        let Some(dock) = self.dock_mut() else { return };
        let Some(from) = dock.pages.iter().position(|page| page.id == id) else {
            return;
        };
        if to >= dock.pages.len() || (from == to && side == dock.size.side) {
            return;
        }
        dock.size.side = side;
        let page = dock.pages.remove(from);
        dock.pages.insert(to, page);
        self.widgets_changed();
    }

    /// Arranges the stack as `to` says, all of it or, when that is no arrangement of the pins
    /// there are, none of it.
    pub fn arrange_widgets(&mut self, to: Arrangement) -> bool {
        let Some(dock) = self.dock.as_mut() else {
            return false;
        };
        if to.width.is_some_and(|width| !width.is_finite()) {
            return false;
        }
        if let Some(stack) = to.stack {
            let Some(pages) = restacked(&dock.pages, &stack) else {
                return false;
            };
            dock.pages = pages;
        }
        dock.size.side = to.side.unwrap_or(dock.size.side);
        dock.size.width = to.width.map_or(dock.size.width, DockSize::kept_width);
        let shows = dock.hidden && to.hidden == Some(false);
        dock.hidden = to.hidden.unwrap_or(dock.hidden);
        if shows {
            self.refresh_widgets();
        }
        self.widgets_changed();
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
        Some(if self.widgets().len() >= LIMIT {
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
        match action {
            WidgetAction::Pin => {
                if self.offer_widget(id) != Some(WidgetAction::Pin) {
                    return;
                }
                let Some(page) = Widget::resolve(&mut self.workspace, id) else {
                    return;
                };
                self.pin_widget(page);
            }
            WidgetAction::Remove => {
                let Some(dock) = self.dock_mut() else { return };
                dock.pages.retain(|page| page.id != id);
                self.dock = self.dock.take().filter(|dock| !dock.pages.is_empty());
            }
            WidgetAction::Full => return,
        }
        self.widgets_changed();
    }

    fn pin_widget(&mut self, mut page: Widget) {
        if let Some(dock) = self.dock_mut() {
            let total: f64 = dock.pages.iter().map(|page| page.weight).sum();
            if total > 0.0 {
                page.weight = total / dock.pages.len() as f64;
            }
            dock.pages.push(page);
            dock.hidden = false;
        } else {
            self.dock = Some(Dock {
                size: DockSize::default(),
                hidden: false,
                pages: vec![page],
            });
        }
    }

    pub(super) fn restore_widgets(&mut self, kept: Option<KeptDock>) {
        let Some(saved) = kept else { return };
        let pages = restore_pages(&mut self.workspace, saved.pages);
        if !pages.is_empty() {
            self.dock = Some(Dock {
                size: saved.size,
                hidden: saved.hidden,
                pages,
            });
        }
    }

    pub(super) fn kept_widgets(&self) -> Option<KeptDock> {
        self.dock.as_ref().map(|dock| KeptDock {
            size: dock.size,
            hidden: dock.hidden,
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

/// `pages` in the order and with the weights of `stack`; `None` unless it names each once.
fn restacked(pages: &[Widget], stack: &[(String, Option<f64>)]) -> Option<Vec<Widget>> {
    let mut left = pages.to_vec();
    let mut pages = Vec::with_capacity(left.len());
    for (id, weight) in stack {
        let mut page = left.remove(left.iter().position(|page| page.id == *id)?);
        page.weight = weight.unwrap_or(page.weight);
        if !valid_weight(page.weight) {
            return None;
        }
        pages.push(page);
    }
    left.is_empty().then_some(pages)
}

fn valid_weight(weight: f64) -> bool {
    (0.0..=f64::from(u32::MAX)).contains(&weight)
}

fn restore_pages(workspace: &mut Workspace, kept: Vec<Widget>) -> Vec<Widget> {
    let mut pages = Vec::new();
    for saved in kept {
        if pages.len() == LIMIT {
            break;
        }
        let Some(mut page) = Widget::restore(workspace, &saved.path) else {
            continue;
        };
        if valid_weight(saved.weight) {
            page.weight = saved.weight;
        }
        if !pages.iter().any(|other: &Widget| other.id == page.id) {
            pages.push(page);
        }
    }
    pages
}
