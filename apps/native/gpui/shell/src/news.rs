//! Wake-ups from outside the UI thread: a picture finished loading, a folder changed on disk
//! (`nr_columns_watch`), or the core answered a request or has news (`nr_transport_open`). Each
//! wakes the window (`kit::wake`), which redraws and first takes in any core news
//! (`Workspace::changed`).
//!
//! Also forwards the core's queued requests to `transport`.

use futures::channel::mpsc::{Receiver, Sender, channel};
use kit::nr::*;
use northroom_core::Relock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// A wake carries no data. The flags below and the core hold all pending work.
/// futures reserves one slot per sender, so a single shared sender and no extra
/// buffer keep exactly one wake pending, even during a burst of filesystem events.
static WAKE: OnceLock<Mutex<Sender<()>>> = OnceLock::new();
/// A listed folder changed on disk; the tree relists before the next draw.
static REFRESH: AtomicBool = AtomicBool::new(false);
/// The core has news; its effects are taken on the next draw.
static WOKEN: AtomicBool = AtomicBool::new(false);

fn wake() {
    if let Some(wake) = WAKE.get() {
        let _ = wake.relock().try_send(());
    }
}

/// Installs the window wake-up (`kit::wake`) and registers it with the core. Wake-ups arrive on
/// the returned receiver, which the app reads on the UI thread.
pub fn start() -> Receiver<()> {
    let (sender, woken) = channel(0);
    let _ = WAKE.set(Mutex::new(sender));
    kit::wake::install(wake);
    nr_transport_open(transport_woken);
    // Dictation (ADR-0022): whether this build can record, and how the window is drawn again
    // when the scribe has written down what was said.
    northroom_core::dictation::ffi::dictation_offer(kit::microphone::records(), wake);
    // A code block's colours, made on the core's own thread (`highlight::blocks`): the window is
    // drawn again to lay the block out in them.
    northroom_core::highlight::blocks::redraw_with(wake);
    // A diagram, drawn on the core's own thread (`diagram`): the window is drawn again to lay
    // its block out as the diagram in place of its source.
    northroom_core::diagram::redraw_with(wake);
    woken
}

/// Watches the shown folders once the drive is open.
pub fn watch() {
    nr_columns_watch(changed_on_disk);
}

/// Called on the core's thread when a folder changes (`nr_columns_watch`).
extern "C" fn changed_on_disk() {
    REFRESH.store(true, Ordering::SeqCst);
    WOKEN.store(true, Ordering::SeqCst);
    wake();
}

/// Called when the core answers or has news (`nr_transport_open`), or a shell request ends
/// (`transport::send`).
extern "C" fn transport_woken() {
    WOKEN.store(true, Ordering::SeqCst);
    wake();
}

/// Whether the core has news since the last call.
pub fn take_news() -> bool {
    WOKEN.swap(false, Ordering::SeqCst)
}

/// Whether folders changed on disk since the last call.
pub fn take_refresh() -> bool {
    REFRESH.swap(false, Ordering::SeqCst)
}

/// Sends the core's queued requests.
pub fn pump_transport() {
    while let Some((id, request)) = transport_next() {
        crate::transport::send(id, request, transport_woken);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_redraw_also_delivers_later_news_and_then_rearms() {
        let (sender, mut pending) = channel(0);
        assert!(WAKE.set(Mutex::new(sender)).is_ok());
        wake();
        changed_on_disk();
        transport_woken();
        assert_eq!(pending.try_recv(), Ok(()));
        assert!(pending.try_recv().is_err());
        assert!(take_news());
        assert!(take_refresh());
        wake();
        assert_eq!(pending.try_recv(), Ok(()));
        assert!(!take_news());
        assert!(!take_refresh());
    }
}
