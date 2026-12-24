//! The system GPUI runs on, as it is, but that its windows are drawn at the person's text size
//! (`super::window`). GPUI has no size of its own to set, and takes its platform as a value.

use super::window;
use futures::channel::oneshot;
use gpui::{
    Action, ActivationPolicy, ActivityGuard, AnyWindowHandle, AppLifecyclePhase,
    BackgroundExecutor, ClipboardItem, ClipboardReadError, CursorStyle, ForegroundExecutor,
    GraphicalEnvironment, Keymap, Menu, MenuItem, OwnedMenu, PathPromptOptions, Platform,
    PlatformDisplay, PlatformGestures, PlatformInfo, PlatformKeyboardLayout,
    PlatformKeyboardMapper, PlatformTextSystem, PlatformWindow, PowerMode, Result,
    ScreenCaptureSource, SystemNotification, SystemNotificationResponse, Task, ThermalState,
    WindowAppearance, WindowButtonLayout, WindowParams, WindowingRequest,
};
use smallvec::SmallVec;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub(super) struct Zoomed(pub(super) Rc<dyn Platform>);

/// Each function as the platform has it. GPUI gives many of them a body that does nothing, so one
/// left out would compile and be lost: `every_function_is_passed_on` finds it.
macro_rules! passed_on {
    ($($(#[$on:meta])* fn $name:ident(&self $(, $value:ident: $kind:ty)*) $(-> $gives:ty)?;)*) => {
        $($(#[$on])* fn $name(&self $(, $value: $kind)*) $(-> $gives)? {
            self.0.$name($($value),*)
        })*
    };
}

impl Platform for Zoomed {
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        Ok(Box::new(window::Zoomed::new(
            self.0.open_window(handle, options)?,
        )))
    }

    passed_on! {
        fn platform_info(&self) -> PlatformInfo;
        fn background_executor(&self) -> BackgroundExecutor;
        fn foreground_executor(&self) -> ForegroundExecutor;
        fn text_system(&self) -> Arc<dyn PlatformTextSystem>;
        fn run(&self, launched: Box<dyn 'static + FnOnce()>);
        fn quit(&self);
        fn set_initial_windowing(&self, request: WindowingRequest);
        fn request_windowing(&self, request: WindowingRequest) -> Task<Result<()>>;
        fn restart(&self, program: Option<PathBuf>, arguments: Vec<OsString>);
        fn activate(&self, ignoring_other_apps: bool);
        fn set_activation_policy(&self, policy: ActivationPolicy);
        fn hide(&self);
        fn hide_other_apps(&self);
        fn unhide_other_apps(&self);
        fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
        fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
        fn on_displays_changed(&self, callback: Box<dyn FnMut()>);
        fn active_window(&self) -> Option<AnyWindowHandle>;
        fn window_stack(&self) -> Option<Vec<AnyWindowHandle>>;
        fn is_screen_capture_supported(&self) -> bool;
        fn screen_capture_sources(
            &self
        ) -> oneshot::Receiver<Result<Vec<Rc<dyn ScreenCaptureSource>>>>;
        fn window_appearance(&self) -> WindowAppearance;
        fn set_window_appearance(&self, appearance: Option<WindowAppearance>);
        fn button_layout(&self) -> Option<WindowButtonLayout>;
        fn open_url(&self, url: &str);
        fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);
        fn register_url_scheme(&self, url: &str) -> Task<Result<()>>;
        fn prompt_for_paths(
            &self,
            options: PathPromptOptions
        ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
        fn prompt_for_new_path(
            &self,
            directory: &Path,
            suggested: Option<&str>
        ) -> oneshot::Receiver<Result<Option<PathBuf>>>;
        fn can_select_mixed_files_and_dirs(&self) -> bool;
        fn reveal_path(&self, path: &Path);
        fn open_with_system(&self, path: &Path);
        fn on_quit(&self, callback: Box<dyn FnMut() -> bool>);
        fn on_reopen(&self, callback: Box<dyn FnMut()>);
        fn on_system_sleep(&self, callback: Box<dyn FnMut()>);
        fn on_system_wake(&self, callback: Box<dyn FnMut()>);
        fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>);
        fn on_memory_warning(&self, callback: Box<dyn FnMut()>);
        fn gestures(&self) -> Option<Rc<dyn PlatformGestures>>;
        fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
        fn get_menus(&self) -> Option<Vec<OwnedMenu>>;
        fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
        fn perform_dock_menu_action(&self, action: usize);
        fn add_recent_document(&self, path: &Path);
        fn update_jump_list(
            &self,
            menus: Vec<MenuItem>,
            entries: Vec<SmallVec<[PathBuf; 2]>>
        ) -> Task<Vec<SmallVec<[PathBuf; 2]>>>;
        fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
        fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>);
        fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);
        fn debug_state(&self) -> serde_json::Value;
        fn thermal_state(&self) -> ThermalState;
        fn on_thermal_state_change(&self, callback: Box<dyn FnMut()>);
        fn prevent_idle_sleep(&self, reason: &str) -> Task<Result<ActivityGuard>>;
        fn power_mode(&self) -> PowerMode;
        fn on_power_mode_change(&self, callback: Box<dyn FnMut()>);
        fn set_app_identity(&self, identifier: &str, name: &str);
        fn show_system_notification(&self, notification: SystemNotification);
        fn dismiss_system_notification(&self, tag: &str) -> Task<()>;
        fn on_system_notification_response(
            &self,
            callback: Box<dyn FnMut(SystemNotificationResponse)>
        );
        fn compositor_name(&self) -> &'static str;
        fn graphical_environment(&self) -> Option<GraphicalEnvironment>;
        fn app_path(&self) -> Result<PathBuf>;
        fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf>;
        fn set_cursor_style(&self, style: CursorStyle);
        fn hide_cursor_until_mouse_moves(&self);
        fn is_cursor_visible(&self) -> bool;
        fn should_auto_hide_scrollbars(&self) -> bool;
        fn read_from_clipboard(&self) -> Option<ClipboardItem>;
        fn write_to_clipboard(&self, item: ClipboardItem);
        fn read_from_clipboard_async(
            &self
        ) -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        #[cfg(target_os = "linux")]
        fn read_from_primary(&self) -> Option<ClipboardItem>;
        #[cfg(target_os = "linux")]
        fn write_to_primary(&self, item: ClipboardItem);
        #[cfg(target_os = "macos")]
        fn read_from_find_pasteboard(&self) -> Option<ClipboardItem>;
        #[cfg(target_os = "macos")]
        fn write_to_find_pasteboard(&self, item: ClipboardItem);
        fn write_credentials(&self, url: &str, name: &str, password: &[u8]) -> Task<Result<()>>;
        #[cfg(target_os = "macos")]
        fn write_credentials_if_not_exists(
            &self,
            url: &str,
            name: &str,
            password: &[u8]
        ) -> Task<Result<bool>>;
        fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        fn delete_credentials(&self, url: &str) -> Task<Result<()>>;
        fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout>;
        fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper>;
        fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// GPUI's own window for tests, which no one else can name, and one of Wayland's, which the
    /// app is not built for: neither can be written here.
    const LEFT_OUT: [&str; 2] = ["as_test", "set_exclusive_edge"];

    /// The functions of GPUI's trait `name`, as its source has them, on every system.
    fn functions(source: &str, name: &str) -> Vec<String> {
        let start = source
            .find(&format!("pub trait {name}: "))
            .unwrap_or_else(|| panic!("GPUI has the trait {name}"));
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").expect("the trait ends")];
        body.lines()
            .filter_map(|line| line.strip_prefix("    fn "))
            .filter_map(|line| line.split(['(', '<']).next())
            .map(str::to_owned)
            .collect()
    }

    /// Where Cargo keeps the source of the GPUI this is built with: a checkout of the commit
    /// `Cargo.lock` names, by the start of its hash. Cargo itself is not asked, since it answers
    /// only with every package of the workspace on the computer.
    fn gpui() -> std::path::PathBuf {
        let locked = Path::new(env!("CARGO_MANIFEST_DIR")).with_file_name("Cargo.lock");
        let locked = std::fs::read_to_string(locked).expect("Cargo.lock");
        let package = locked
            .split("[[package]]")
            .find(|package| package.lines().any(|line| line == "name = \"gpui\""))
            .expect("GPUI is locked");
        let source = package.lines().find(|line| line.starts_with("source = "));
        let commit = source.and_then(|source| source.trim_end_matches('"').rsplit('#').next());
        let commit = commit.expect("GPUI comes from a commit");
        let home = std::env::var_os("CARGO_HOME").map(std::path::PathBuf::from);
        let home = home.or_else(|| Some(std::env::home_dir()?.join(".cargo")));
        let checkouts = home.expect("Cargo's folder").join("git/checkouts");
        let folders = |folder: &Path| -> Vec<std::path::PathBuf> {
            let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
            inside.map(|entry| entry.path()).collect()
        };
        let is_it = |folder: &std::path::PathBuf| {
            let name = folder.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.len() > 6 && commit.starts_with(name))
        };
        folders(&checkouts)
            .iter()
            .flat_map(|repository| folders(repository))
            .filter(is_it)
            .map(|checkout| checkout.join("crates/gpui/src/platform.rs"))
            .find(|source| source.is_file())
            .unwrap_or_else(|| panic!("no checkout of {commit} in {}", checkouts.display()))
    }

    /// One that GPUI gives a body and this leaves out would do nothing in the app.
    #[test]
    fn every_function_is_passed_on() {
        let source = std::fs::read_to_string(gpui()).expect("GPUI's source");
        for (name, passes) in [
            ("Platform", include_str!("platform.rs")),
            ("PlatformWindow", include_str!("window.rs")),
        ] {
            let functions = functions(&source, name);
            assert!(functions.len() > 50, "{name}: {functions:?}");
            let lost: Vec<&String> = functions
                .iter()
                .filter(|each| !LEFT_OUT.contains(&each.as_str()))
                .filter(|each| !passes.contains(&format!("fn {each}(")))
                .collect();
            assert!(lost.is_empty(), "{name} loses {lost:?}");
        }
    }
}
