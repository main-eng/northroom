//! The app's icon in the Dock and wherever else the system shows a running app.

use super::appkit::{Id, application, ns_string};
use objc2::{class, msg_send};
use std::path::Path;

/// What the Dock's plug-in listens for (`shell/dock/NorthroomDock.m`).
const CHANGED: &str = "com.northroom.app.icon";

/// Shows the picture in `file` as the app's icon while it runs, or the bundle's own for `None`.
/// The system neither rounds such a picture nor leaves room round it.
pub fn show_app_icon(file: Option<&Path>) {
    // SAFETY: called on the main thread once the application object exists. The image is owned
    // here and kept by the application; a file it can't read gives nil, the bundle's own icon.
    unsafe {
        let image: Id = match file {
            Some(file) => {
                let image: Id = msg_send![class!(NSImage), alloc];
                msg_send![image, initWithContentsOfFile: ns_string(&file.to_string_lossy())]
            }
            None => std::ptr::null_mut(),
        };
        let _: () = msg_send![application(), setApplicationIconImage: image];
        if !image.is_null() {
            let _: () = msg_send![image, release];
        }
    }
}

/// Tells the Dock's plug-in to read the icon's file again.
pub fn tell_dock() {
    // SAFETY: the name is copied by the call, and nothing goes with it.
    unsafe {
        let center: Id = msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
        let nothing: Id = std::ptr::null_mut();
        let _: () = msg_send![
            center,
            postNotificationName: ns_string(CHANGED),
            object: nothing,
            userInfo: nothing,
            deliverImmediately: true
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{runtime::Bool, sel};

    /// A message whose types are not the method's is only caught where it is sent, in a debug
    /// build, and no test may change the Dock.
    #[test]
    fn the_messages_have_the_types_the_system_takes() {
        class!(NSImage)
            .verify_sel::<(Id,), Id>(sel!(initWithContentsOfFile:))
            .expect("a picture is read");
        class!(NSApplication)
            .verify_sel::<(Id,), ()>(sel!(setApplicationIconImage:))
            .expect("the icon is set");
        class!(NSDistributedNotificationCenter)
            .verify_sel::<(Id, Id, Id, Bool), ()>(
                sel!(postNotificationName:object:userInfo:deliverImmediately:),
            )
            .expect("the Dock is told");
    }
}
