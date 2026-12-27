//! The menu a right click on text opens. The core says what it offers (`menus::text`), and the
//! view the text is in says what the text takes. A choice does what the Edit menu's does, to the
//! view that has the keys, which stay in the text while the menu is open (`Menus::open_over_text`).

use crate::controls::input::{Copy, Cut, Paste, SelectAll};
use crate::menu::{Again, Menus, Run};
use crate::menu_model::{Entry, Menu};
use crate::platform::{
    COPIES_PICTURES, catch_copy, clipboard_holds_paste, copy_picture, follow_address,
    selected_in_a_web_page, send_words, stop_catching, write_clipboard,
};
use gpui::{Action, AnyWindowHandle, App, Entity, Global, Pixels, Point, WeakEntity, Window};
use northroom_core::menus::Role;
use northroom_core::menus::ffi::{menu_picture, menu_text};
use northroom_core::menus::text::{COPY_IMAGE_ENTRY, COPY_LINK_ENTRY, OPEN_LINK_ENTRY};
pub use northroom_core::menus::text::{Send, Takes, Text};
use std::rc::Rc;

/// What the window does after a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// A link opened in a tab: the window catches up.
    Opened,
    /// There were no selected words to act on: the window says so.
    NothingSelected,
}

type Tells = Rc<dyn Fn(Told, &mut Window, &mut App)>;

/// The window's menus, where every text opens its own, and who is told of a choice.
struct Shown {
    menus: WeakEntity<Menus>,
    tells: Tells,
}

impl Global for Shown {}

/// Texts open their menus in `menus` from now on, and `tells` hears of what the window has to do.
pub fn install(
    menus: &Entity<Menus>,
    tells: impl Fn(Told, &mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    cx.set_global(Shown {
        menus: menus.downgrade(),
        tells: Rc::new(tells),
    });
}

/// Tells the window `told`, once what is being updated is done.
fn tell(told: Told, window: &mut Window, cx: &mut App) {
    let Some(shown) = cx.try_global::<Shown>() else {
        return;
    };
    let tells = shown.tells.clone();
    window.defer(cx, move |window, cx| tells(told, window, cx));
}

/// What a right click was on, besides the text in the view that has the keys.
#[derive(Clone, Debug, Default)]
pub struct On {
    /// The window point clicked, where the system's panels open.
    pub at: Point<Pixels>,
    /// The address of the link there.
    pub link: Option<String>,
    /// The file of the picture there.
    pub picture: Option<String>,
    /// The selected words, where the view that has the keys can't be asked for them.
    pub words: Option<String>,
}

impl On {
    /// On text at `at`, or on the `link` there.
    pub fn text(at: Point<Pixels>, link: Option<String>) -> Self {
        Self {
            at,
            link,
            ..Self::default()
        }
    }
}

/// Opens the menu for `text`, clicked `on`.
pub fn open(text: Text, on: On, window: &mut Window, cx: &mut App) {
    let menu = menu_text(as_it_stands(text, &on, cx));
    let at = on.at;
    let run: Run = Rc::new(move |entry, window, cx| {
        choose(entry, &on, window, cx);
    });
    show(menu, at, run, window, cx);
}

/// Opens the menu of the picture file at `path`, which has no words to take. None opens where a
/// picture can't be copied.
pub fn open_picture(path: String, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if !COPIES_PICTURES {
        return;
    }
    let run: Run = Rc::new(move |_, _, cx| copy_picture(&path, cx));
    show(menu_picture(), at, run, window, cx);
}

/// `text` with what the clipboard and what the pointer is `on` add to its menu.
pub fn as_it_stands(text: Text, on: &On, cx: &App) -> Text {
    Text {
        pastes: clipboard_holds_paste(cx),
        link: on.link.is_some(),
        picture: COPIES_PICTURES && on.picture.is_some(),
        ..text
    }
}

/// Opens `menu`, a text's entries with others or carried out another way, at window point `at`.
pub fn show(menu: Menu, at: Point<Pixels>, run: Run, window: &mut Window, cx: &mut App) {
    let shown = cx.try_global::<Shown>();
    let Some(menus) = shown.and_then(|shown| shown.menus.upgrade()) else {
        return;
    };
    let same = menu.clone();
    let again: Again = Rc::new(move |_| same.clone());
    menus.update(cx, |menus, cx| {
        menus.open_over_text(menu, at, run, again, window, cx)
    });
}

/// Does what `entry` of a text's menu does, to the view that has the keys or to what the click
/// was `on`. False when the entry is not one of a text's.
pub fn choose(entry: &Entry, on: &On, window: &mut Window, cx: &mut App) -> bool {
    match (entry.id.as_str(), &on.link, &on.picture) {
        (OPEN_LINK_ENTRY, Some(link), _) => {
            if follow_address(link, false, cx) {
                tell(Told::Opened, window, cx);
            }
        }
        (COPY_LINK_ENTRY, Some(link), _) => write_clipboard(link, cx),
        (COPY_IMAGE_ENTRY, _, Some(picture)) => copy_picture(picture, cx),
        (id, ..) => {
            if let Some(what) = Send::of(id) {
                match &on.words {
                    Some(words) => send_or_say(what, words, on.at, window, cx),
                    None => send(what, on.at, window, cx),
                }
                return true;
            }
            let Some(action) = action_of(entry.role) else {
                return false;
            };
            window.dispatch_action(action, cx);
        }
    }
    true
}

/// Has the system do `what` with the words selected in the view that has the keys, in a panel at
/// window point `at`. The view says them as it says them to the clipboard (`catch_copy`), and a
/// web page as it does to a service. With none selected the window is told.
pub fn send(what: Send, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let Some(words) = selected_in_a_web_page(window) {
        return send_or_say(what, &words, at, window, cx);
    }
    let handle = window.window_handle();
    // An action reaches its view once this update is done, and so does what goes round it.
    window.defer(cx, move |_, _| {
        catch_copy(Box::new(move |words, cx| {
            cx.defer(move |cx| send_heard(what, &words, at, handle, cx));
        }));
    });
    window.dispatch_action(Box::new(Copy), cx);
    window.defer(cx, |window, cx| {
        if stop_catching() {
            tell(Told::NothingSelected, window, cx);
        }
    });
}

/// Has the system do `what` with `words`, which the view in `window` said were selected.
fn send_heard(what: Send, words: &str, at: Point<Pixels>, window: AnyWindowHandle, cx: &mut App) {
    let sent = window.update(cx, |_, window, cx| {
        send_or_say(what, words, at, window, cx);
    });
    if let Err(error) = sent {
        eprintln!("words\tthe window closed before its words were read: {error}");
    }
}

/// Has the system do `what` with `words` without the space around them, or tells the window that
/// they are none. A selection often begins with the end of the line before, and Windows opens no
/// sheet whose title, the first line, is empty.
fn send_or_say(what: Send, words: &str, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    match words.trim() {
        "" => tell(Told::NothingSelected, window, cx),
        words => send_words(what, words, at, window),
    }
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
