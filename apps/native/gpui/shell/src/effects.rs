//! Carries out the platform side of an `NrEffect` the core returns after a menu entry, dialog
//! answer, rename, drop or palette command.

use crate::workspace::Workspace;
use gpui::{App, Bounds, Context, Pixels, Point, Window, size};
use kit::lists::rename::Said;
use kit::nr::*;
use kit::text_menu::Send;
use std::path::{Path, PathBuf};

pub fn carry_out(
    workspace: &mut Workspace,
    said: Said,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    match said.effect {
        NrEffect::Nothing | NrEffect::Changed | NrEffect::Stays => {}
        NrEffect::Refresh => nr_columns_refresh(),
        NrEffect::Quit => cx.quit(),
        NrEffect::Toast => workspace
            .overlay
            .toast(&said.text, &said.detail, window, cx),
        NrEffect::Prompt => workspace.show_dialog(window, cx),
        NrEffect::TogglePalette => workspace.overlay.toggle_palette(window, cx),
        NrEffect::Rename => workspace.rename(&said.text, window, cx),
        NrEffect::NamePage => workspace.name_page(window, cx),
        NrEffect::OpenAddress => cx.open_url(&said.text),
        NrEffect::CheckForUpdates => crate::updates::request(true, cx),
        NrEffect::ChooseDrive => choose_drive(window, cx),
        NrEffect::OpenWithSystem => open_elsewhere(&said.text),
        NrEffect::OpenDiagnosticLogs => {
            let folder = kit::core::text(&nr_log_directory());
            if !folder.is_empty() {
                open_elsewhere(&folder);
            }
        }
        NrEffect::ShowWindow => come_forward(window, cx),
        NrEffect::Page => crate::screens::page::menu_chosen(window, cx),
        NrEffect::CopyFiles => kit::platform::write_clipboard_files(&paths_of(&said.text), cx),
        // A folder's menu anchors the sheet where it opened (`overlay::menu`). Here it anchors
        // at the pointer.
        NrEffect::Share => {
            let at = Bounds::new(window.mouse_position(), size(Pixels::ZERO, Pixels::ZERO));
            share(&paths_of(&said.text), at, window);
        }
        NrEffect::Reveal => reveal(&paths_of(&said.text)),
        // Chosen in the menu bar, away from the words, so the panel opens in the window's middle.
        NrEffect::SendWords => {
            if let Some(what) = Send::of(&said.text) {
                let middle = Bounds::new(Point::default(), window.viewport_size()).center();
                kit::text_menu::send(what, middle, window, cx);
            }
            return;
        }
        NrEffect::Paste => {
            if let Some(pasted) = kit::lists::paste_files(cx) {
                carry_out(workspace, pasted, window, cx);
            }
        }
        // A folder's menu imports by itself (`overlay::menu`); this is the File menu's Import….
        NrEffect::ImportFiles => {
            import_files(&said.text, cx.entity(), window, cx);
            return;
        }
        // Only a folder's menu sends this, and it handles it itself (`overlay::menu`).
        NrEffect::Open => {
            eprintln!("gpui\tthe effect Open comes only from a folder's menu")
        }
    }
    workspace.changed(window, cx);
}

/// Brings the window in front of the other apps'. A check never does: it would take the person from
/// theirs.
pub fn come_forward(window: &mut Window, cx: &mut App) {
    if nr_launch().unattended {
        return;
    }
    cx.activate(true);
    window.activate_window();
}

/// Lets the user pick a new drive folder (`nr_selection_choose`). A refused folder gets a system
/// alert with the reason.
fn choose_drive(window: &mut Window, cx: &mut Context<Workspace>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(kit::core::text(&nr_folder_picker_button()).into()),
    });
    cx.spawn_in(window, async move |workspace, cx| {
        let Ok(Ok(Some(paths))) = picked.await else {
            return;
        };
        let Some(folder) = paths.first() else {
            return;
        };
        let support = kit::core::c(&kit::core::text(&nr_path(NrPath::Support)));
        let folder = kit::core::c(&folder.to_string_lossy());
        // SAFETY: NUL-terminated paths.
        let refusal =
            kit::core::text(&unsafe { nr_selection_choose(support.as_ptr(), folder.as_ptr()) });
        let _ = workspace.update_in(cx, |workspace, window, cx| {
            if !refusal.is_empty() {
                let none: [gpui::PromptButton; 0] = [];
                drop(window.prompt(
                    gpui::PromptLevel::Warning,
                    &kit::core::text(&nr_choose_refused()),
                    Some(&refusal),
                    &none,
                    cx,
                ));
            }
            workspace.changed(window, cx);
        });
    })
    .detach();
}

/// Splits an effect's text into one path per line.
pub fn paths_of(lines: &str) -> Vec<PathBuf> {
    lines.lines().map(PathBuf::from).collect()
}

/// How drive files are handed to the system.
#[derive(Clone, Copy, Debug)]
enum Handed {
    Share,
    Reveal,
}

impl Handed {
    /// The word a check's log writes before each path.
    fn word(self) -> &'static str {
        match self {
            Self::Share => "shared",
            Self::Reveal => "revealed",
        }
    }
}

/// In a check, logs each path as `word<TAB>path` to `NR_OPEN_LOG` (or stderr) instead of opening
/// the share sheet, Finder or another app, matching how the core logs `nr_take_opened_elsewhere`.
/// Returns whether this is a check.
fn logged_in_check(handed: Handed, paths: &[PathBuf]) -> bool {
    use std::io::Write;
    if !nr_launch().unattended {
        return false;
    }
    let lines: String = paths
        .iter()
        .map(|path| format!("{}\t{}\n", handed.word(), path.display()))
        .collect();
    match std::env::var_os("NR_OPEN_LOG") {
        Some(log) => {
            let written = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
                .and_then(|mut file| file.write_all(lines.as_bytes()));
            if let Err(error) = written {
                eprintln!("{} was not written: {error}", Path::new(&log).display());
            }
        }
        None => eprint!("{lines}"),
    }
    true
}

/// Opens the system's share sheet for the files at `paths`, pointing at `at` in the window.
pub fn share(paths: &[PathBuf], at: Bounds<Pixels>, window: &Window) {
    if logged_in_check(Handed::Share, paths) {
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    kit::platform::share(paths, window, at);
    // Linux has no share sheet: the file is shown in its folder, to send from there.
    #[cfg(target_os = "linux")]
    {
        let _ = (at, window);
        kit::platform::reveal(paths);
    }
}

/// Shows the files at `paths` selected in the system's file manager.
fn reveal(paths: &[PathBuf]) {
    if !logged_in_check(Handed::Reveal, paths) {
        kit::platform::reveal(paths);
    }
}

/// Carries out effects left by background drive work, such as a failed Compress notice
/// (`nr_drive_work_take`).
pub fn carry_out_left(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    loop {
        let said = Said::of(&nr_drive_work_take());
        if said.effect == NrEffect::Nothing {
            break;
        }
        carry_out(workspace, said, window, cx);
    }
}

/// Shows the system open panel, labelled `button`, and copies the chosen files and folders into
/// the folder the menu acts in (`nr_folder_import`).
pub fn import_files(
    button: &str,
    workspace: gpui::Entity<Workspace>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: true,
        directories: true,
        multiple: true,
        prompt: Some(button.to_owned().into()),
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        let paths: Vec<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let _ = handle.update(cx, |_, window, cx| {
            let paths = kit::core::c(&paths.join("\n"));
            // SAFETY: a NUL-terminated list.
            let said = Said::refused(&unsafe { nr_folder_import(paths.as_ptr()) });
            workspace.update(cx, |workspace, cx| carry_out(workspace, said, window, cx));
        });
    })
    .detach();
}

/// Opens a file the window can't show in its default app (`nr_take_opened_elsewhere`). Checks
/// never reach this; the core logs to `NR_OPEN_LOG` instead.
/// A notice says when no application took it.
pub fn open_elsewhere(path: &str) {
    let path = northroom_core::paths::plain(Path::new(path));
    let unopened = path.clone();
    kit::platform::open_in_application(path, move || {
        northroom_core::app_ffi::nothing_opened(&unopened);
    });
}
