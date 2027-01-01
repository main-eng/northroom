//! Key routing. A key goes first to the focused view (a list, column, board, field, open file,
//! menu, dialog or palette). Keys it ignores reach the window (`window_key`), which runs the menu
//! bar entry with that shortcut, as AppKit key equivalents do (`menu_bar::key`): ⌘K opens the
//! palette, ⌘T Home. While a native view has AppKit focus (a live page's web view, a PDF),
//! the window runs nothing: AppKit sends keys to that view, and unhandled ones reach the menu
//! bar, whose items (hidden ones too) carry every shortcut.
//!
//! Off a Mac Control is what ⌘ is on one (`kit::keys`), so the same shortcuts are pressed with it.

use crate::menu_bar::{self, BarEntry, BarMenu};
use crate::workspace::Workspace;
use gpui::{Context, KeyDownEvent, Keystroke, Window};
use kit::core::text;
use kit::nr::*;
use northroom_core::menus::shortcuts::pressed;

/// Finds the entry in `menus` or their submenus with `shortcut`.
fn with_shortcut<'a>(menus: &'a [BarMenu], shortcut: &str) -> Option<&'a BarEntry> {
    menus.iter().find_map(|menu| {
        menu.entries.iter().find_map(|entry| {
            if entry.enabled && entry.shortcut == shortcut {
                return Some(entry);
            }
            entry
                .submenu
                .as_ref()
                .and_then(|submenu| with_shortcut(std::slice::from_ref(submenu), shortcut))
        })
    })
}

/// The shortcut `keystroke` is, as the menu bar writes it: one key held with ⌘ or Control.
fn shortcut_of(keystroke: &Keystroke) -> Option<String> {
    let held = kit::keys::press(keystroke).held;
    if held & (NR_HELD_COMMAND | NR_HELD_CONTROL) == 0 {
        return None;
    }
    let (key, held) = one_key(keystroke, held)?;
    Some(text(&nr_shortcut_text(u32::from(key), held)))
}

/// The key pressed and what is `held` with it, as the menu bar has them; none for a key with a
/// name.
fn one_key(keystroke: &Keystroke, held: u32) -> Option<(char, u32)> {
    let mut characters = keystroke.key.chars();
    let (Some(key), None) = (characters.next(), characters.next()) else {
        return None;
    };
    Some(if cfg!(target_os = "macos") {
        (key, held)
    } else {
        in_the_menu_bar(key, held)
    })
}

/// What a press says while a command's keys are asked for (`shortcuts::page`).
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    /// Escape: they stay as they are.
    Stop,
    /// These keys, as the settings file has them; Delete, or Backspace, is none.
    Keys(String),
}

pub fn said(keystroke: &Keystroke) -> Said {
    let held = kit::keys::press(keystroke).held;
    match keystroke.key.as_str() {
        "escape" if held == 0 => Said::Stop,
        "backspace" | "delete" if held == 0 => Said::Keys(String::new()),
        name => Said::Keys(match one_key(keystroke, held) {
            Some((key, held)) => pressed(&key.to_string(), held),
            None => pressed(name, held),
        }),
    }
}

/// A press off a Mac as the menu bar has it. There a key with Shift is named by what it types,
/// Shift left out for most, so the `+` over a `=` may have it and `>` is `.` with it. Control with
/// Y makes a change again, as with Shift and Z.
fn in_the_menu_bar(key: char, held: u32) -> (char, u32) {
    match (key, held & !NR_HELD_SHIFT) {
        ('+' | '=' | '-' | '0', plain) => (key, plain),
        ('>', _) => ('.', held | NR_HELD_SHIFT),
        ('y', NR_HELD_COMMAND) => ('z', held | NR_HELD_SHIFT),
        _ => (key, held),
    }
}

/// Handles a key no view took by running the menu bar entry with that shortcut.
pub fn window_key(
    workspace: &mut Workspace,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    #[cfg(target_os = "macos")]
    if kit::platform::hosted_has_keys(window) {
        return;
    }
    let Some(shortcut) = shortcut_of(&event.keystroke) else {
        return;
    };
    let menus = menu_bar::menus();
    let Some(entry) = with_shortcut(&menus, &shortcut) else {
        return;
    };
    if menu_bar::key(entry, workspace, window, cx) {
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    #[test]
    fn a_press_while_keys_are_asked_for_is_those_keys_none_or_the_end_of_it() {
        let press = |key: &str, modifiers: Modifiers| {
            said(&Keystroke {
                modifiers,
                key: key.to_owned(),
                key_char: None,
            })
        };
        let none = Modifiers::default();
        assert_eq!(press("escape", none), Said::Stop);
        for key in ["backspace", "delete"] {
            assert_eq!(press(key, none), Said::Keys(String::new()));
        }
        let command = pressed("", NR_HELD_COMMAND);
        for key in ["k", ",", "escape", "enter", "f5"] {
            let keys = Said::Keys(format!("{command}{key}"));
            assert_eq!(press(key, Modifiers::command()), keys);
        }
        assert_eq!(press("a", none), Said::Keys("a".into()));
    }

    #[test]
    fn a_shortcut_pressed_reads_as_the_menu_bar_writes_it() {
        let modifiers = Modifiers::command();
        for key in ['+', '=', '-', '0', 'k', '['] {
            let pressed = Keystroke {
                modifiers,
                key: key.to_string(),
                key_char: None,
            };
            let shown = text(&nr_shortcut_text(u32::from(key), NR_HELD_COMMAND));
            assert_eq!(shortcut_of(&pressed), Some(shown), "{key}");
        }
        let (command, shift) = (NR_HELD_COMMAND, NR_HELD_SHIFT);
        for (pressed, shown) in [
            (('+', command | shift), ('+', command)),
            (('>', command), ('.', command | shift)),
            (('y', command), ('z', command | shift)),
            (('k', command), ('k', command)),
            (('t', command | shift), ('t', command | shift)),
        ] {
            assert_eq!(in_the_menu_bar(pressed.0, pressed.1), shown);
        }
    }
}
