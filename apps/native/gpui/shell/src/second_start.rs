//! What a second start of the app hands to this window (`northroom_core::second_start`): it opens as
//! what a Mac's system hands over does, and the window comes forward when the person is who asked.

use crate::workspace::Workspace;
use gpui::{App, Global, WindowHandle};
use northroom_core::columns::Arrival;
use northroom_core::second_start::{Handed, Listening};

struct Listens(Listening);

impl Global for Listens {}

/// Takes in later starts from now on, when this one could listen for them.
pub fn install(listening: Option<Listening>, cx: &mut App) {
    if let Some(listening) = listening {
        cx.set_global(Listens(listening));
    }
}

/// The app quits: a start from now on opens a window of its own, once this one has kept its tabs
/// (`close`).
pub fn refuse(cx: &App) {
    if let Some(listens) = cx.try_global::<Listens>() {
        listens.0.refuse();
    }
}

/// This window has kept what the next one reads.
pub fn close(cx: &mut App) {
    if cx.has_global::<Listens>() {
        cx.remove_global::<Listens>();
    }
}

/// Opens what later starts handed over since the last call. A window that is gone takes nothing:
/// those open their own.
pub fn take_in(window: WindowHandle<Workspace>, cx: &mut App) {
    if window.read(cx).is_err() {
        return refuse(cx);
    }
    let handed = cx.try_global::<Listens>().map(|listens| listens.0.take());
    for handed in handed.unwrap_or_default() {
        open(&handed, window, cx);
    }
}

/// What it opens is told before the window comes forward, which then shows it at once
/// (`columns::Arrivals`).
fn open(handed: &Handed, window: WindowHandle<Workspace>, cx: &mut App) {
    match &handed.arrival {
        Some(Arrival::File(path)) => crate::open_path(&path.to_string_lossy()),
        Some(Arrival::Page(address)) => crate::open_url(address),
        None => {}
    }
    if handed.comes_forward() {
        let _ = window.update(cx, |_, window, cx| crate::effects::come_forward(window, cx));
    }
}
