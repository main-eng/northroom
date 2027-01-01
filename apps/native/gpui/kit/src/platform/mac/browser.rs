//! Whether Northroom is the default browser, and opening a web address outside it while it is.
//! macOS makes an app the default browser when a person has it open all their HTML files (the
//! Finder's Change All), so this is no rare case for an app that shows them.

use super::appkit::{Id, ns_string};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::ffi::{CStr, c_char};

/// An app macOS says can open a web address.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Browser {
    identifier: String,
    /// It is open now, so it is most likely the one the person browses with.
    running: bool,
}

/// Which of `browsers`, in the order macOS lists them, the default first, an address goes to in
/// place of this app, `own`. `None` where this app is not the default, or there is no other.
fn another(browsers: &[Browser], own: &str) -> Option<usize> {
    if browsers.first()?.identifier != own {
        return None;
    }
    let others = || {
        browsers
            .iter()
            .enumerate()
            .filter(|(_, browser)| browser.identifier != own)
    };
    let running = others().find(|(_, browser)| browser.running);
    running.or_else(|| others().next()).map(|(at, _)| at)
}

/// Whether macOS opens the web address `address` in this app: it is the default browser.
pub fn is_default_browser(address: &str) -> bool {
    // SAFETY: as in `open_in_another_browser`.
    unsafe {
        let url: Id = msg_send![class!(NSURL), URLWithString: ns_string(address)];
        let own = identifier(msg_send![class!(NSBundle), mainBundle]);
        let (false, Some(own)) = (url.is_null(), own) else {
            return false;
        };
        let workspace: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
        let default: Id = msg_send![workspace, URLForApplicationToOpenURL: url];
        browser(default).is_some_and(|default| default.identifier == own)
    }
}

/// Opens `address` in the browser the person has besides Northroom, when Northroom is the default
/// one. False when it is not, and the system's own way serves.
pub fn open_in_another_browser(address: &str) -> bool {
    // SAFETY: AppKit's shared workspace and autoreleased objects, on the main thread. A null
    // answer to any of these is checked or answers a message with null.
    unsafe {
        let url: Id = msg_send![class!(NSURL), URLWithString: ns_string(address)];
        let own = identifier(msg_send![class!(NSBundle), mainBundle]);
        let (false, Some(own)) = (url.is_null(), own) else {
            return false;
        };
        let workspace: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
        let apps = apps_for(workspace, url);
        let browsers: Vec<Browser> = apps.iter().map(|(_, browser)| browser.clone()).collect();
        let Some(at) = another(&browsers, &own) else {
            return false;
        };
        let urls: Id = msg_send![class!(NSArray), arrayWithObject: url];
        let setup: Id = msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
        let told: *mut block2::Block<dyn Fn(*mut AnyObject, *mut AnyObject)> = std::ptr::null_mut();
        let _: () = msg_send![
            workspace,
            openURLs: urls,
            withApplicationAtURL: apps[at].0,
            configuration: setup,
            completionHandler: told
        ];
        true
    }
}

/// The apps that open `url`, an `NSURL`, each by its own URL: the default first, then all of them
/// as macOS lists them.
///
/// # Safety
/// Called on the main thread with the shared workspace and an autoreleased URL.
unsafe fn apps_for(workspace: Id, url: Id) -> Vec<(Id, Browser)> {
    // SAFETY: as in `open_in_another_browser`; the list holds as many as it says.
    unsafe {
        let default: Id = msg_send![workspace, URLForApplicationToOpenURL: url];
        let listed: Id = msg_send![workspace, URLsForApplicationsToOpenURL: url];
        let count: usize = msg_send![listed, count];
        let all = (0..count).map(|at| -> Id { msg_send![listed, objectAtIndex: at] });
        std::iter::once(default)
            .chain(all)
            .filter_map(|app| Some((app, browser(app)?)))
            .collect()
    }
}

/// The app at `app`, an `NSURL` or null.
///
/// # Safety
/// Called on the main thread with an autoreleased URL.
unsafe fn browser(app: Id) -> Option<Browser> {
    if app.is_null() {
        return None;
    }
    // SAFETY: as in `open_in_another_browser`.
    unsafe {
        let identifier = identifier(msg_send![class!(NSBundle), bundleWithURL: app])?;
        let running: Id = msg_send![
            class!(NSRunningApplication),
            runningApplicationsWithBundleIdentifier: ns_string(&identifier)
        ];
        let running: usize = msg_send![running, count];
        Some(Browser {
            identifier,
            running: running > 0,
        })
    }
}

/// The identifier of `bundle`, an `NSBundle` or null. `None` for a program with none.
///
/// # Safety
/// Called on the main thread.
unsafe fn identifier(bundle: Id) -> Option<String> {
    // SAFETY: a message to null answers null; the text is read before its string goes.
    unsafe {
        let name: Id = msg_send![bundle, bundleIdentifier];
        if name.is_null() {
            return None;
        }
        let text: *const c_char = msg_send![name, UTF8String];
        (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browsers(named: &[(&str, bool)]) -> Vec<Browser> {
        let browser = |&(identifier, running): &(&str, bool)| Browser {
            identifier: identifier.to_owned(),
            running,
        };
        named.iter().map(browser).collect()
    }

    const OWN: &str = "com.northroom.app";

    #[test]
    fn an_address_leaves_for_the_browser_that_is_open_when_this_app_is_the_default() {
        let listed = browsers(&[
            (OWN, true),
            (OWN, true),
            ("safari", false),
            ("chrome", true),
        ]);
        assert_eq!(another(&listed, OWN), Some(3));
        let listed = browsers(&[(OWN, true), ("safari", false), ("chrome", false)]);
        assert_eq!(another(&listed, OWN), Some(1), "none is open");
    }

    #[test]
    fn the_system_s_own_way_serves_when_another_app_is_the_default_or_there_is_none() {
        let listed = browsers(&[("chrome", true), (OWN, true), ("safari", false)]);
        assert_eq!(another(&listed, OWN), None);
        assert_eq!(another(&browsers(&[(OWN, true)]), OWN), None);
        assert_eq!(another(&[], OWN), None);
    }

    /// Asks the system for real, which only a debug build checks the types of.
    #[test]
    fn a_program_that_is_no_app_leaves_the_address_to_the_system() {
        assert!(!is_default_browser("https://example.com/"));
        assert!(!open_in_another_browser("https://example.com/"));
        // SAFETY: on this thread alone, with the shared workspace and an autoreleased URL.
        let apps = unsafe {
            let address = ns_string("https://example.com/");
            let workspace = msg_send![class!(NSWorkspace), sharedWorkspace];
            apps_for(workspace, msg_send![class!(NSURL), URLWithString: address])
        };
        let named = |name: &str| apps.iter().any(|(_, app)| app.identifier == name);
        assert!(named("com.apple.Safari"), "every Mac has it");
    }
}
