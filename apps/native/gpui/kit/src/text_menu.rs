//! The menu a right click on text opens. The core says what it offers (`menus::text`), and the
//! view the text is in says what the text takes. A choice does what the Edit menu's does, to the
//! view that has the keys, which stay in the text while the menu is open (`Menus::open_over_text`).

use crate::controls::input::{Copy, Cut, Paste, SelectAll};
use crate::menu::{Again, Menus, Run};
use crate::menu_model::{Entry, Menu};
use crate::platform::{clipboard_holds_paste, write_clipboard};
use gpui::{Action, App, Entity, Global, Pixels, Point, WeakEntity, Window};
use northroom_core::menus::Role;
use northroom_core::menus::ffi::menu_text;
use northroom_core::menus::text::COPY_LINK_ENTRY;
pub use northroom_core::menus::text::{Takes, Text};
use std::rc::Rc;

/// The window's menus, where every text opens its own.
struct Shown(WeakEntity<Menus>);

impl Global for Shown {}

/// Texts open their menus in `menus` from now on.
pub fn install(menus: &Entity<Menus>, cx: &mut App) {
    cx.set_global(Shown(menus.downgrade()));
}

/// Opens the menu for `text` at window point `at`. `link` is the address of the link there.
pub fn open(
    text: Text,
    link: Option<String>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let menu = menu_text(as_it_stands(text, link.as_deref(), cx));
    let run: Run = Rc::new(move |entry, window, cx| {
        choose(entry, link.as_deref(), window, cx);
    });
    show(menu, at, run, window, cx);
}

/// `text` with what the clipboard and the `link` under the pointer add to its menu.
pub fn as_it_stands(text: Text, link: Option<&str>, cx: &App) -> Text {
    Text {
        pastes: clipboard_holds_paste(cx),
        link: link.is_some(),
        ..text
    }
}

/// Opens `menu`, a text's entries with others or carried out another way, at window point `at`.
pub fn show(menu: Menu, at: Point<Pixels>, run: Run, window: &mut Window, cx: &mut App) {
    let shown = cx.try_global::<Shown>();
    let Some(menus) = shown.and_then(|shown| shown.0.upgrade()) else {
        return;
    };
    let same = menu.clone();
    let again: Again = Rc::new(move |_| same.clone());
    menus.update(cx, |menus, cx| {
        menus.open_over_text(menu, at, run, again, window, cx)
    });
}

/// Does what `entry` of a text's menu does, to the view that has the keys. False when the entry
/// is not one of a text's.
pub fn choose(entry: &Entry, link: Option<&str>, window: &mut Window, cx: &mut App) -> bool {
    if entry.id == COPY_LINK_ENTRY {
        if let Some(link) = link {
            write_clipboard(link, cx);
        }
        return true;
    }
    let Some(action) = action_of(entry.role) else {
        return false;
    };
    window.dispatch_action(action, cx);
    true
}

/// What the Edit menu sends for `role`, one of a text menu's.
fn action_of(role: Role) -> Option<Box<dyn Action>> {
    Some(match role {
        Role::Cut => Box::new(Cut),
        Role::Copy => Box::new(Copy),
        Role::Paste => Box::new(Paste),
        Role::SelectAll => Box::new(SelectAll),
        _ => return None,
    })
}
