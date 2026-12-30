//! The threads that read what pages ask for: the core answers each request, which may read files
//! and rewrite a page, so not on the main thread, which is busy taking every picture a web view
//! draws. This computer's own pages share one thread. A page of another computer's drive has one
//! of its own, since that computer may take its time or be off, and no other page waits for that.
//! Either way a page is answered one request at a time, in their order.

use crate::core::{HostCore, Reply};
use std::sync::{Arc, LazyLock, Weak, mpsc};

/// Takes a reply, on the thread that read it.
type Done = Box<dyn FnOnce(Reply) + Send>;

struct Read {
    /// Weak: a page that was closed is read nothing more for.
    core: Weak<HostCore>,
    address: String,
    range: String,
    done: Done,
}

/// Where one page's requests are read.
#[derive(Clone)]
pub struct Reader(mpsc::Sender<Read>);

static OWN: LazyLock<Reader> = LazyLock::new(Reader::start);

impl Reader {
    /// The one for the page of `core`.
    pub fn of(core: &HostCore) -> Self {
        if core.is_elsewhere() {
            Self::start()
        } else {
            OWN.clone()
        }
    }

    /// A thread that ends once nobody has requests for it any more.
    fn start() -> Self {
        let (sender, reads) = mpsc::channel::<Read>();
        std::thread::Builder::new()
            .name("northroom-scene-files".into())
            .spawn(move || {
                for read in reads {
                    if let Some(core) = read.core.upgrade() {
                        (read.done)(core.answer(&read.address, &read.range));
                    }
                }
            })
            .expect("the reading thread starts");
        Self(sender)
    }

    /// Reads `address` for `core`, with its `Range` header (empty when none), then calls `done`.
    pub fn read(
        &self,
        core: &Arc<HostCore>,
        address: String,
        range: String,
        done: impl FnOnce(Reply) + Send + 'static,
    ) {
        let _ = self.0.send(Read {
            core: Arc::downgrade(core),
            address,
            range,
            done: Box::new(done),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const LONG: Duration = Duration::from_secs(20);

    fn page(folder: &std::path::Path) -> Arc<HostCore> {
        let file = folder.join("Page.html");
        std::fs::write(&file, "<h1>A page</h1>").expect("a page");
        HostCore::page(&file.to_string_lossy())
    }

    #[test]
    fn a_page_is_read_for_in_order_and_another_reader_does_not_wait_for_it() {
        let folder = std::env::temp_dir().join(format!("nr-reader-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let core = page(&folder);
        assert!(!core.is_elsewhere());
        let (own, waits) = (Reader::of(&core), Reader::start());
        let (held, holds) = mpsc::channel::<()>();
        let (says, hears) = mpsc::channel();
        let entry = core.entry();
        let tells = says.clone();
        waits.read(&core, entry.clone(), String::new(), move |_| {
            let _ = holds.recv_timeout(LONG);
            let _ = tells.send("first");
        });
        let tells = says.clone();
        waits.read(&core, entry.clone(), String::new(), move |_| {
            let _ = tells.send("second");
        });
        own.read(&core, entry.clone(), String::new(), move |reply| {
            assert_eq!(reply.status, 200);
            let _ = says.send("own");
        });
        assert_eq!(hears.recv_timeout(LONG), Ok("own"));
        held.send(()).expect("it is let go on");
        assert_eq!(hears.recv_timeout(LONG), Ok("first"));
        assert_eq!(hears.recv_timeout(LONG), Ok("second"));

        // Nothing more is read for a page that was closed.
        let (says, hears) = mpsc::channel::<()>();
        let (held, holds) = mpsc::channel::<()>();
        let other = page(&folder);
        waits.read(&other, entry.clone(), String::new(), move |_| {
            let _ = holds.recv_timeout(LONG);
        });
        waits.read(&core, entry, String::new(), move |_| {
            let _ = says.send(());
        });
        drop(core);
        held.send(()).expect("it is let go on");
        assert_eq!(
            hears.recv_timeout(LONG),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        let _ = std::fs::remove_dir_all(&folder);
    }
}
