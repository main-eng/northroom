//! The share sheet, revealing files in Finder, and the name of a file's default app.

use super::appkit::{Id, file_urls, view_of};
use objc2::{class, msg_send};
use std::path::PathBuf;

/// AppKit's `NSRect`, measured from the view's bottom left.
#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

// SAFETY: Core Graphics' `CGRect`, a `CGPoint` then a `CGSize`, each two doubles.
unsafe impl objc2::encode::Encode for Rect {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
        "CGRect",
        &[
            objc2::encode::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
            objc2::encode::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]),
        ],
    );
}

/// `NSRectEdgeMinY`: the sheet opens below its anchor.
const BELOW: usize = 1;

/// Opens the share sheet (`NSSharingServicePicker`) for `paths`, anchored at `at` (window points
/// from the top left).
pub fn share(paths: &[PathBuf], window: &gpui::Window, at: gpui::Bounds<gpui::Pixels>) {
    share_items(file_urls(paths), window, at);
}

/// Opens the share sheet for `items`, an `NSArray` of what AppKit shares: URLs, strings.
pub fn share_items(items: Id, window: &gpui::Window, at: gpui::Bounds<gpui::Pixels>) {
    let view = view_of(window);
    // GPUI's view isn't flipped; its origin is at the bottom left.
    let at = crate::zoom::system(at, crate::zoom::backing_scale(window));
    let place = Rect {
        x: at.x,
        y: crate::zoom::system_height(window) - at.y - at.height,
        width: at.width,
        height: at.height,
    };
    // SAFETY: the picker is created, shown and released on the main thread; AppKit retains it
    // while the sheet is open.
    unsafe {
        let picker: Id = msg_send![class!(NSSharingServicePicker), alloc];
        let picker: Id = msg_send![picker, initWithItems: items];
        let _: () = msg_send![
            picker,
            showRelativeToRect: place,
            ofView: view,
            preferredEdge: BELOW
        ];
        let _: () = msg_send![picker, release];
    }
}

/// Selects `paths` in Finder, in as few windows as it needs (`activateFileViewerSelectingURLs:`).
pub fn reveal(paths: &[PathBuf]) {
    // SAFETY: the shared workspace and autoreleased URLs.
    unsafe {
        let workspace: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
        let _: () = msg_send![workspace, activateFileViewerSelectingURLs: file_urls(paths)];
    }
}
