//! Session alerts outside the window: a system notification when an unseen session starts
//! waiting for the user, taken back once they have seen the session, and on a Mac the waiting
//! count on the Dock icon. The core decides which sessions are news and which notices are seen
//! (`session_news`). Clicking a notification shows its session, like its row in the tray menu
//! (`nr_menu_run`).

use crate::effects;
use crate::workspace::Workspace;
use gpui::{App, SystemNotification, Window, WindowHandle};
use kit::core::c;
use kit::lists::rename::Said;
use kit::nr::*;

/// Makes a clicked notification show its session in `handle`'s window. Call once at launch.
pub fn install(handle: WindowHandle<Workspace>, cx: &mut App) {
    cx.on_system_notification_response(move |response, cx| {
        let _ = handle.update(cx, |workspace, window, cx| {
            let entry = c(&response.tag);
            // SAFETY: a NUL-terminated string.
            let said = Said::of(&unsafe { nr_menu_run(NrMenu::Tray, entry.as_ptr()) });
            effects::carry_out(workspace, said, window, cx);
        });
    });
}

/// Notifies about sessions that just started waiting, takes back the notices of those seen
/// since, and updates the Dock count. Checks stay silent.
pub fn tell(window: &Window, cx: &mut App) {
    if nr_launch().unattended {
        return;
    }
    let news = session_news(window.is_window_active());
    for entry in &news.withdrawn {
        cx.dismiss_system_notification(entry).detach();
    }
    // The skin's sound for what came to wait, while the person lets sounds play (ADR-0027).
    #[cfg(target_os = "macos")]
    if let Some(sound) = &news.sound {
        kit::platform::play_sound(&sound.to_string_lossy());
    }
    for notice in news.notices {
        cx.show_system_notification(SystemNotification {
            tag: notice.entry.into(),
            title: notice.title.into(),
            body: notice.body.into(),
            actions: Vec::new(),
        });
    }
    #[cfg(target_os = "macos")]
    kit::platform::badge_dock(sessions_waiting());
}
