//! Dropping files that don't exist yet. A screenshot's floating thumbnail, a Mail attachment or
//! a Photos picture is dragged as a promise (`NSFilePromiseProvider`): the app it is dropped on
//! names a folder and the source writes the file there. GPUI's window registers for file names
//! only and reads nothing else, so such a drag passes over the window as if it carried nothing.
//!
//! This registers GPUI's window for promises too and answers two of its dragging methods for
//! them. It is the window, not its view, that GPUI registers and whose class has the methods.
//! While the drag is over the window GPUI is told files are coming, so drop targets show as
//! they do for Finder files. On the drop the promised files are written to a fresh folder, and
//! once they are there the drop is handed to GPUI again as a plain drop of those files, so
//! every `on_drop` of `ExternalPaths` takes promised files with no code of its own.
//!
//! GPUI also takes no drop while the last thing it was given was a key: it counts nothing as
//! under the pointer then, and a drag from another app moves the pointer without GPUI being
//! told. So a file dropped right after typing was lost. Every drag from another app that
//! enters the window is therefore first told to GPUI's view as the pointer moving there.

use super::appkit::{Id, Point, ns_string, path_of_url};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, NSObjectProtocol, Sel};
use objc2::{AnyThread, DefinedClass, class, define_class, msg_send, sel};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// The pasteboard type GPUI reads dropped files from: a list of paths.
const FILE_NAMES: &str = "NSFilenamesPboardType";

/// What a stand-in drag answers with.
struct Carries {
    pasteboard: Retained<AnyObject>,
    at: Point,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    #[unsafe(super = NSObject)]
    #[name = "NRPromisedDrag"]
    #[ivars = Carries]
    struct StandIn;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for StandIn {}

    /// The three questions GPUI asks of a drag (`NSDraggingInfo`).
    impl StandIn {
        #[unsafe(method(draggingPasteboard))]
        fn pasteboard(&self) -> Id {
            Retained::as_ptr(&self.ivars().pasteboard).cast_mut()
        }

        #[unsafe(method(draggingLocation))]
        fn location(&self) -> Point {
            self.ivars().at
        }

        /// Never this window: promised files come from outside the app.
        #[unsafe(method(draggingSource))]
        fn source(&self) -> Id {
            std::ptr::null_mut()
        }
    }
);

impl StandIn {
    /// A drag of `paths` at `at` (window points, as `draggingLocation` gives them), on a
    /// pasteboard of its own that holds them as GPUI reads them.
    fn of(paths: &[PathBuf], at: Point) -> Retained<Self> {
        // SAFETY: AppKit's pasteboard calls with live, autoreleased arguments.
        unsafe {
            let pasteboard: Id = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
            let kind = ns_string(FILE_NAMES);
            let kinds: Id = msg_send![class!(NSArray), arrayWithObject: kind];
            let _: isize = msg_send![
                pasteboard,
                declareTypes: kinds,
                owner: std::ptr::null_mut::<AnyObject>()
            ];
            let names: Id = msg_send![class!(NSMutableArray), arrayWithCapacity: paths.len()];
            for path in paths {
                let _: () = msg_send![names, addObject: ns_string(&path.to_string_lossy())];
            }
            let _: Bool = msg_send![pasteboard, setPropertyList: names, forType: kind];
            let pasteboard =
                Retained::retain(pasteboard).expect("AppKit makes a pasteboard when asked");
            let carries = Carries { pasteboard, at };
            msg_send![super(Self::alloc().set_ivars(carries)), init]
        }
    }

    /// Frees the pasteboard's name in the pasteboard server.
    fn done(&self) {
        // SAFETY: this stand-in's own pasteboard.
        unsafe {
            let _: () = msg_send![&*self.ivars().pasteboard, releaseGlobally];
        }
    }

    fn id(&self) -> Id {
        std::ptr::from_ref(self).cast::<AnyObject>().cast_mut()
    }
}

/// `NSFilePromiseReceiver`, as an object to put in an array.
fn receiver_class() -> Id {
    std::ptr::from_ref::<AnyClass>(class!(NSFilePromiseReceiver))
        .cast::<AnyObject>()
        .cast_mut()
}

/// The promises on `pasteboard` as an array of `NSFilePromiseReceiver`s, or `None` when it
/// carries none, or carries real files too (Finder's drags; GPUI takes those itself).
///
/// # Safety
/// `pasteboard` is a live `NSPasteboard`.
unsafe fn promises(pasteboard: Id) -> Option<Id> {
    // SAFETY: per the caller; the arrays are autoreleased.
    unsafe {
        if pasteboard.is_null() {
            return None;
        }
        let names: Id = msg_send![class!(NSArray), arrayWithObject: ns_string(FILE_NAMES)];
        let named: Id = msg_send![pasteboard, availableTypeFromArray: names];
        if !named.is_null() {
            return None;
        }
        let classes: Id = msg_send![class!(NSArray), arrayWithObject: receiver_class()];
        let found: Id = msg_send![
            pasteboard,
            readObjectsForClasses: classes,
            options: std::ptr::null_mut::<AnyObject>()
        ];
        if found.is_null() {
            return None;
        }
        let count: usize = msg_send![found, count];
        (count > 0).then_some(found)
    }
}

/// The files still to come from one drop, and those that came.
struct Gathered {
    awaited: usize,
    paths: Vec<PathBuf>,
}

impl Gathered {
    /// One promise is kept, with `file`, or broken, with `error`. The files that came, once
    /// the last one has.
    ///
    /// # Safety
    /// `file` is a live file `NSURL` or null.
    unsafe fn took(&mut self, file: Id, error: Id) -> Option<Vec<PathBuf>> {
        if error.is_null() && !file.is_null() {
            // SAFETY: per the caller.
            self.paths.push(unsafe { path_of_url(file) });
        }
        self.awaited = self.awaited.saturating_sub(1);
        (self.awaited == 0).then(|| std::mem::take(&mut self.paths))
    }
}

/// How many files the receivers in `receivers` are promised, all told.
///
/// # Safety
/// `receivers` is a live array of `NSFilePromiseReceiver`s.
unsafe fn promised(receivers: Id) -> usize {
    // SAFETY: per the caller.
    unsafe {
        let count: usize = msg_send![receivers, count];
        let mut awaited = 0;
        for index in 0..count {
            let receiver: Id = msg_send![receivers, objectAtIndex: index];
            let kinds: Id = msg_send![receiver, fileTypes];
            let files: usize = msg_send![kinds, count];
            awaited += files;
        }
        awaited
    }
}

/// Asks every receiver in `receivers` to have its files written into `folder`, answering on
/// `queue` (an `NSOperationQueue`). `then` runs once, on that queue, with the files that
/// arrived, when the last promise is kept or broken; it doesn't run when none arrived.
///
/// # Safety
/// `receivers` is a live array of `NSFilePromiseReceiver`s and `queue` a live queue.
unsafe fn receive(
    receivers: Id,
    folder: &Path,
    queue: Id,
    then: impl Fn(Vec<PathBuf>) + Send + Sync + 'static,
) {
    // SAFETY: per the caller; AppKit copies the block and keeps it until the last file.
    unsafe {
        let count: usize = msg_send![receivers, count];
        let awaited = promised(receivers);
        if awaited == 0 {
            return;
        }
        let gathered = Arc::new(Mutex::new(Gathered {
            awaited,
            paths: Vec::new(),
        }));
        let then = Arc::new(then);
        let into: Id = msg_send![
            class!(NSURL),
            fileURLWithPath: ns_string(&folder.to_string_lossy()),
            isDirectory: true
        ];
        let options: Id = msg_send![class!(NSDictionary), dictionary];
        for index in 0..count {
            let receiver: Id = msg_send![receivers, objectAtIndex: index];
            let gathered = gathered.clone();
            let then = then.clone();
            // Called once per promised file, with the file or the reason there is none.
            let reader = RcBlock::new(move |file: Id, error: Id| {
                // SAFETY: AppKit hands the block a live file URL, or none with the reason.
                let arrived = gathered.lock().expect("no reader panics").took(file, error);
                if let Some(arrived) = arrived.filter(|arrived| !arrived.is_empty()) {
                    then(arrived);
                }
            });
            let _: () = msg_send![
                receiver,
                receivePromisedFilesAtDestination: into,
                options: options,
                operationQueue: queue,
                reader: &*reader
            ];
        }
    }
}

/// A new folder for one drop's files, so equal names from two drops never meet. It is in the
/// user's temporary folder, which the system clears of files left unused.
fn fresh_folder() -> Option<PathBuf> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = std::env::temp_dir()
        .join("northroom-drops")
        .join(format!("{}-{now}", std::process::id()));
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// Each window that takes promised files with GPUI's view in it, both as addresses. They
/// live as long as the app.
static VIEWS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

/// AppKit's number for the pointer moving with no button held (`NSEventTypeMouseMoved`).
const POINTER_MOVED: usize = 5;

/// Tells GPUI's view in `window` that the pointer moved to `at` (window points, as
/// `draggingLocation` gives them), which is what a drag over the window is and GPUI is not
/// otherwise told. Until it is, GPUI takes no drop after a key was pressed.
///
/// # Safety
/// On the main thread; `window` is a live window.
unsafe fn pointer_moved(window: Id, at: Point) {
    let views = VIEWS.lock().expect("no holder panics");
    let Some(&(_, view)) = views.iter().find(|(known, _)| *known == window as usize) else {
        return;
    };
    drop(views);
    // SAFETY: per the caller; the view was live when its window registered and lives as long.
    unsafe {
        let number: isize = msg_send![window, windowNumber];
        let moved: Id = msg_send![
            class!(NSEvent),
            mouseEventWithType: POINTER_MOVED,
            location: at,
            modifierFlags: 0usize,
            timestamp: 0.0f64,
            windowNumber: number,
            context: std::ptr::null_mut::<AnyObject>(),
            eventNumber: 0isize,
            clickCount: 0isize,
            pressure: 0.0f32
        ];
        if !moved.is_null() {
            let _: () = msg_send![view as Id, mouseMoved: moved];
        }
    }
}

/// GPUI's own `draggingEntered:` and `performDragOperation:`.
static OWN_ENTERED: OnceLock<Imp> = OnceLock::new();
static OWN_PERFORM: OnceLock<Imp> = OnceLock::new();

type Entered = unsafe extern "C-unwind" fn(Id, Sel, Id) -> usize;
type Perform = unsafe extern "C-unwind" fn(Id, Sel, Id) -> Bool;

fn own_entered() -> Entered {
    // SAFETY: the slot holds a method of types `Q@:@`.
    unsafe { std::mem::transmute(*OWN_ENTERED.get().expect("GPUI's own answer is kept")) }
}

fn own_perform() -> Perform {
    // SAFETY: the slot holds a method of types `c@:@`.
    unsafe { std::mem::transmute(*OWN_PERFORM.get().expect("GPUI's own answer is kept")) }
}

/// `-[GPUIWindow draggingEntered:]`: a drag of promises enters as a drag of files still to come,
/// so GPUI starts a file drag and drop targets show. Any other drag is GPUI's.
extern "C-unwind" fn entered(this: Id, selector: Sel, drag: Id) -> usize {
    // SAFETY: AppKit calls on the main thread with a live drag.
    unsafe {
        let pasteboard: Id = msg_send![drag, draggingPasteboard];
        let at: Point = msg_send![drag, draggingLocation];
        // A drag begun in this app has a source, and GPUI saw its pointer all along.
        let source: Id = msg_send![drag, draggingSource];
        if source.is_null() {
            pointer_moved(this, at);
        }
        if promises(pasteboard).is_none() {
            return own_entered()(this, selector, drag);
        }
        let coming = StandIn::of(&[], at);
        let answer = own_entered()(this, selector, coming.id());
        coming.done();
        answer
    }
}

/// `-[GPUIWindow performDragOperation:]`: a drop of promises is accepted, its files are written,
/// and the drop is handed to GPUI when they are there. Any other drop is GPUI's.
extern "C-unwind" fn perform(this: Id, selector: Sel, drag: Id) -> Bool {
    // SAFETY: AppKit calls on the main thread with a live drag.
    unsafe {
        let pasteboard: Id = msg_send![drag, draggingPasteboard];
        let Some(receivers) = promises(pasteboard) else {
            return own_perform()(this, selector, drag);
        };
        let Some(folder) = fresh_folder() else {
            return Bool::NO;
        };
        let at: Point = msg_send![drag, draggingLocation];
        // The window lives as long as the app: closing it quits the app.
        let window = this as usize;
        let main: Id = msg_send![class!(NSOperationQueue), mainQueue];
        receive(receivers, &folder, main, move |files| {
            // SAFETY: on the main queue, outside any GPUI event.
            hand_over(window as Id, &files, at);
        });
        // AppKit now sends `concludeDragOperation:`, which ends GPUI's drag of files to come.
        Bool::YES
    }
}

/// Hands GPUI a whole drop of `files` at `at`: the drag enters, is released, and ends.
///
/// # Safety
/// On the main thread; `window` is GPUI's live window.
unsafe fn hand_over(window: Id, files: &[PathBuf], at: Point) {
    let drop = StandIn::of(files, at);
    // SAFETY: per the caller; the stand-in answers what GPUI asks of a drag.
    unsafe {
        pointer_moved(window, at);
        own_entered()(window, sel!(draggingEntered:), drop.id());
        own_perform()(window, sel!(performDragOperation:), drop.id());
        let _: () = msg_send![window, concludeDragOperation: drop.id()];
    }
    drop.done();
}

/// Makes `window` take drops of promised files (a screenshot's thumbnail, a Mail attachment)
/// as it takes Finder's files. The methods are replaced once, on the class of the first window
/// given (GPUI's window class, which its windows share); each window registers for the
/// promises itself. The view is left unregistered: a view that is registered is asked before
/// its window, and GPUI's view has no answers of its own.
pub fn accept_promised_files(window: &gpui::Window) {
    let view: Id = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::AppKit(handle)) => handle.ns_view.as_ptr().cast(),
        _ => panic!("a GPUI window on a Mac has an AppKit view"),
    };
    // SAFETY: on the main thread with the window's live view, which is in its window. The
    // replacements have their selectors' types, and GPUI's window class, which lives for the
    // app's lifetime, implements both selectors.
    unsafe {
        let native: Id = msg_send![view, window];
        assert!(!native.is_null(), "a GPUI view is in its window");
        let kinds: Id = msg_send![class!(NSMutableArray), arrayWithObject: ns_string(FILE_NAMES)];
        let promised: Id = msg_send![class!(NSFilePromiseReceiver), readableDraggedTypes];
        let _: () = msg_send![kinds, addObjectsFromArray: promised];
        let _: () = msg_send![native, registerForDraggedTypes: kinds];
        let mut views = VIEWS.lock().expect("no holder panics");
        if !views.iter().any(|(known, _)| *known == native as usize) {
            views.push((native as usize, view as usize));
        }
        drop(views);

        let class: *const AnyClass = msg_send![native, class];
        let replace = |selector: Sel, with: Imp, slot: &OnceLock<Imp>| {
            let method = (*class)
                .instance_method(selector)
                .expect("GPUI's window takes drags");
            if slot.set(method.implementation()).is_ok() {
                // The types are ignored for a method the class already has.
                objc2::ffi::class_replaceMethod(class.cast_mut(), selector, with, c"Q@:@".as_ptr());
            }
        };
        replace(
            sel!(draggingEntered:),
            std::mem::transmute::<Entered, Imp>(entered),
            &OWN_ENTERED,
        );
        replace(
            sel!(performDragOperation:),
            std::mem::transmute::<Perform, Imp>(perform),
            &OWN_PERFORM,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test at a time asks AppKit about a pasteboard: asked for the first time by
    /// several threads at once, it has thrown.
    static TURN: Mutex<()> = Mutex::new(());

    fn turn() -> std::sync::MutexGuard<'static, ()> {
        TURN.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and this class does not implement
        // Drop.
        #[unsafe(super = NSObject)]
        #[name = "NRTestPromiser"]
        struct Promiser;

        // SAFETY: no requirements.
        unsafe impl NSObjectProtocol for Promiser {}

        /// A source app's side of a promise (`NSFilePromiseProviderDelegate`).
        impl Promiser {
            #[unsafe(method(filePromiseProvider:fileNameForType:))]
            fn name(&self, _provider: Id, _kind: Id) -> Id {
                ns_string("Screenshot.png")
            }

            /// Never asked here: AppKit asks only inside a real drop.
            #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
            fn write(&self, _provider: Id, _to: Id, done: &block2::Block<dyn Fn(Id)>) {
                done.call((std::ptr::null_mut(),));
            }
        }
    );

    /// A promise of a PNG on a pasteboard, as a screenshot's thumbnail drags one, is found as
    /// one receiver of one file. AppKit keeps a promise only inside a real drop, so writing
    /// the file is not checked here.
    #[test]
    fn a_promise_on_a_pasteboard_is_found() {
        let _turn = turn();
        // SAFETY: AppKit's own classes with live arguments, on the test's own pasteboard.
        unsafe {
            let promiser: Retained<Promiser> =
                msg_send![super(Promiser::alloc().set_ivars(())), init];
            let provider: Id = msg_send![class!(NSFilePromiseProvider), alloc];
            let provider: Id = msg_send![
                provider,
                initWithFileType: ns_string("public.png"),
                delegate: &*promiser
            ];
            let pasteboard: Id = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
            let _: isize = msg_send![pasteboard, clearContents];
            let written: Id = msg_send![class!(NSArray), arrayWithObject: provider];
            let wrote: Bool = msg_send![pasteboard, writeObjects: written];
            assert!(wrote.as_bool(), "the promise is on the pasteboard");
            let receivers = promises(pasteboard).expect("the pasteboard carries a promise");
            let count: usize = msg_send![receivers, count];
            let receiver: Id = msg_send![receivers, objectAtIndex: 0usize];
            let kinds: Id = msg_send![receiver, fileTypes];
            let files: usize = msg_send![kinds, count];
            let _: () = msg_send![pasteboard, releaseGlobally];
            let _: () = msg_send![provider, release];
            assert_eq!((count, files), (1, 1));
        }
    }

    /// A drag of real files is left to GPUI, and so is one that carries nothing.
    #[test]
    fn files_and_empty_drags_are_not_promises() {
        let _turn = turn();
        let files = StandIn::of(&[PathBuf::from("/tmp/a.png")], Point { x: 0.0, y: 0.0 });
        // SAFETY: the test's own pasteboards.
        unsafe {
            let carried: Id = msg_send![&*files, draggingPasteboard];
            assert!(promises(carried).is_none());
            let empty: Id = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
            assert!(promises(empty).is_none());
            let _: () = msg_send![empty, releaseGlobally];
        }
        files.done();
    }

    /// A stand-in drag answers with its files as GPUI reads a drag's files, and with its place.
    #[test]
    fn a_stand_in_carries_its_files_as_gpui_reads_them() {
        let _turn = turn();
        let paths = vec![
            PathBuf::from("/tmp/northroom-drops/1/Screenshot ✓.png"),
            PathBuf::from("/tmp/northroom-drops/1/Notes"),
        ];
        let drag = StandIn::of(&paths, Point { x: 3.0, y: 4.0 });
        // SAFETY: the stand-in's own answers.
        let read: Vec<PathBuf> = unsafe {
            let pasteboard: Id = msg_send![&*drag, draggingPasteboard];
            let names: Id = msg_send![pasteboard, propertyListForType: ns_string(FILE_NAMES)];
            let count: usize = msg_send![names, count];
            (0..count)
                .map(|index| {
                    let name: Id = msg_send![names, objectAtIndex: index];
                    let bytes: *const std::ffi::c_char = msg_send![name, UTF8String];
                    PathBuf::from(std::ffi::CStr::from_ptr(bytes).to_string_lossy().as_ref())
                })
                .collect()
        };
        // SAFETY: the stand-in's own answers.
        let (at, source): (Point, Id) = unsafe {
            (
                msg_send![&*drag, draggingLocation],
                msg_send![&*drag, draggingSource],
            )
        };
        drag.done();
        assert_eq!(read, paths);
        assert_eq!((at.x, at.y), (3.0, 4.0));
        assert!(source.is_null());
    }
}
