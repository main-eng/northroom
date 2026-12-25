//! Keeps the app's icon as the person has it (`settings::appearance::icon`): drawn again when the
//! theme, the mode or the choice is another, off the UI thread, and never otherwise.

use gpui::App;
use kit::app_icon::Kept;
use kit::nr::{nr_launch, nr_theme_revision};
use northroom_core::app_ffi::{app_icon, app_icon_file};
use northroom_core::skin::icon::Icon;
use std::cell::RefCell;

#[derive(Default)]
struct State {
    /// The look the icon was last asked for (`nr_theme_revision`). Asking reads the theme's
    /// folder, which is too much for each change of the app's.
    seen: Option<u64>,
    /// What the icon was last made to be, once it was looked at: the choice may have changed while
    /// the app was closed.
    is: Option<Option<Icon>>,
    making: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// What the icon is to be, when the look is another and the icon with it.
fn wanted() -> Option<Option<Icon>> {
    STATE.with_borrow_mut(|state| {
        let look = Some(nr_theme_revision());
        if state.making || state.seen == look {
            return None;
        }
        state.seen = look;
        let wanted = app_icon();
        state.making = state.is.as_ref() != Some(&wanted);
        state.making.then_some(wanted)
    })
}

/// Has the icon made if it is to be another. One change at a time: what changed meanwhile is made
/// once this is done, so a run through the themes makes only the last.
pub fn follow(cx: &mut App) {
    let Some(wanted) = wanted() else {
        return;
    };
    let made = cx.background_executor().spawn({
        let wanted = wanted.clone();
        async move { kit::app_icon::keep(wanted.as_ref(), &app_icon_file()) }
    });
    cx.spawn(async move |cx| {
        let kept = made.await;
        cx.update(|cx| {
            show(kept);
            STATE.with_borrow_mut(|state| {
                state.is = Some(wanted);
                state.making = false;
            });
            follow(cx);
        });
    })
    .detach();
}

/// Shows the icon in the Dock, which a check leaves alone.
fn show(kept: Kept) {
    if nr_launch().unattended {
        return;
    }
    let file = app_icon_file();
    kit::platform::show_app_icon(kept.there.then_some(file.as_path()));
    if kept.changed {
        kit::platform::tell_dock();
    }
}
