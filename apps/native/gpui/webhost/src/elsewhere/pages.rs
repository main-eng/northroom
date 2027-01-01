//! Live pages on Windows and Linux, matching `mac/html_page.rs`. The core decides, the platform
//! engine loads and draws, and every call is a future.

use super::engine::Engine;
use super::files::Files;
use super::{Drawing, Input, WebEvent};
use crate::core::{self, HostError, HostLog};
use crate::picture::Picture;
use northroom_core::page::host::ffi::{
    NR_HOST_NO_PICTURE, NR_HOST_NOT_LOADED, NR_HOST_PAGE_FAILED,
};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// A script's result: its text if it returned a string, `None` for any other value, or the
/// exception message.
pub type Said = Result<Option<String>, String>;

/// Options for creating a web view.
pub(crate) struct Setup {
    pub files: Rc<Files>,
    /// Injected into every frame of every document before the page's own scripts.
    pub scripts: Vec<String>,
    /// The view size in CSS pixels, rendered at one pixel per CSS pixel.
    pub width: u32,
    pub height: u32,
    /// Mutes all page audio.
    pub silent: bool,
    /// The core's error code to report if the view cannot be created.
    pub failure: u32,
}

/// The bridge script. `window.__nrPost(message)` posts JSON through `send`, the engine's own
/// messaging function for a top-level document (or null). Subframes post through the top
/// frame, which shares their origin.
pub(crate) fn bridge_script(send: &str) -> String {
    format!(
        "(function () {{ var direct = window.top === window ? ({send}) : null;\
         var send = function (text) {{ if (direct) {{ direct(text); }} else if (window.top !== window && window.top.__nrSend) {{ window.top.__nrSend(text); }} }};\
         Object.defineProperty(window, '__nrSend', {{ value: send }});\
         window.__nrPost = function (message) {{ send(JSON.stringify(message)); }};\
         }})();"
    )
}

type Loaded = dyn Fn(Option<HostError>);
type Hears = dyn Fn(&str);

struct PageInner {
    files: Rc<Files>,
    setup: RefCell<Option<Setup>>,
    engine: RefCell<Option<Rc<Engine>>>,
    started: Cell<bool>,
    on_loaded: RefCell<Option<Box<Loaded>>>,
    /// Called with each message the page posts.
    on_said: RefCell<Option<Box<Hears>>>,
    /// The size requested before the view exists.
    size: Cell<(u32, u32)>,
    /// Whether it leaves clear what the page does not paint (`HtmlPage::set_clear`).
    clear: Cell<bool>,
}

impl PageInner {
    fn loaded(&self, result: Option<HostError>) {
        if let Some(loaded) = self.on_loaded.borrow().as_ref() {
            loaded(result);
        }
    }

    fn said(&self, message: &str) {
        self.files.received(message);
        if let Some(said) = self.on_said.borrow().as_ref() {
            said(message);
        }
    }

    fn reload(&self) {
        if let Some(engine) = self.engine.borrow().as_ref() {
            engine.reload();
        }
    }
}

/// A drive HTML file run as a live page, like `mac/html_page.rs`: its folder served over the
/// page host's scheme, the network blocked, no state kept between openings. A shell draws its
/// snapshots (`picture`) and forwards the user's input (`input`).
pub struct HtmlPage {
    inner: Rc<PageInner>,
    /// The HTML file, and below it the folder it is served from.
    pub file: PathBuf,
    pub folder: PathBuf,
}

impl HtmlPage {
    pub fn new(file: &Path) -> Self {
        let scripts = vec![core::page_errors_script(), core::page_menu_script()];
        Self::on(core::HostCore::page(&file.to_string_lossy()), file, scripts)
    }

    /// The page of `file` for pictures of it only (`picture`), which nobody sees or hears. Give it
    /// a size (`resize`) before it is started.
    pub fn unseen(file: &Path, look: core::Look) -> Self {
        let host = core::HostCore::look(&file.to_string_lossy(), look);
        let page = Self::on(host, file, vec![core::page_errors_script()]);
        if let Some(setup) = page.inner.setup.borrow_mut().as_mut() {
            setup.silent = true;
        }
        page
    }

    fn on(host: Arc<core::HostCore>, file: &Path, scripts: Vec<String>) -> Self {
        let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let files = Files::new(host);
        // Placeholder until the showing view is laid out.
        let size = (800, 600);
        let setup = Setup {
            files: files.clone(),
            scripts,
            width: size.0,
            height: size.1,
            silent: false,
            failure: NR_HOST_PAGE_FAILED,
        };
        Self {
            inner: Rc::new(PageInner {
                files,
                setup: RefCell::new(Some(setup)),
                engine: RefCell::new(None),
                started: Cell::new(false),
                on_loaded: RefCell::new(None),
                on_said: RefCell::new(None),
                size: Cell::new(size),
                clear: Cell::new(false),
            }),
            file: file.to_path_buf(),
            folder,
        }
    }

    pub fn on_loaded(&self, loaded: impl Fn(Option<HostError>) + 'static) {
        *self.inner.on_loaded.borrow_mut() = Some(Box::new(loaded));
    }

    pub fn on_said(&self, said: impl Fn(&str) + 'static) {
        *self.inner.on_said.borrow_mut() = Some(Box::new(said));
    }

    /// Creates the web view with the network blocked, then loads the page.
    pub async fn start(&self) {
        if self.inner.started.replace(true) {
            return;
        }
        let Some(mut setup) = self.inner.setup.borrow_mut().take() else {
            return;
        };
        (setup.width, setup.height) = self.inner.size.get();
        let weak: Weak<PageInner> = Rc::downgrade(&self.inner);
        let opened = Engine::open(
            setup,
            Box::new(move |event| {
                let Some(inner) = weak.upgrade() else { return };
                match event {
                    WebEvent::Loaded => inner.loaded(None),
                    WebEvent::Failed(why) => {
                        inner.loaded(Some(HostError::of(NR_HOST_PAGE_FAILED, &why)))
                    }
                    // Reload after a crash when the core says live pages do.
                    WebEvent::Ended => {
                        if inner.files.core.crash_reloads() {
                            inner.reload();
                        }
                    }
                    WebEvent::Message(body) => inner.said(&body),
                }
            }),
        )
        .await;
        match opened {
            Err(error) => self.inner.loaded(Some(error)),
            Ok(engine) => {
                let (width, height) = self.inner.size.get();
                engine.resize(width, height);
                engine.set_clear(self.inner.clear.get());
                engine.load(&self.inner.files.entry());
                *self.inner.engine.borrow_mut() = Some(engine);
            }
        }
    }

    /// Reloads the page from its current files.
    pub fn reload(&self) {
        self.inner.reload();
    }

    pub fn log(&self) -> &HostLog {
        &self.inner.files.log
    }

    /// Folder-relative paths of the files the page has read so far.
    pub fn served(&self) -> std::collections::BTreeSet<String> {
        self.inner.files.log.served()
    }

    /// Evaluates `script` in the page.
    pub async fn evaluate(&self, script: &str) -> Said {
        let engine = self.inner.engine.borrow().clone();
        match engine {
            Some(engine) => engine.evaluate(script).await,
            None => Err(HostError::of(NR_HOST_NOT_LOADED, "").to_string()),
        }
    }

    /// Whether a database the page queried (`window.__nr.sql`) was changed by someone else since.
    /// Reports each change once, for `tell_data_changed`.
    pub fn data_changed(&self) -> bool {
        self.inner.files.core.data_changed()
    }

    /// Tells the page a database it queried changed by firing `nr:change` on its window.
    pub async fn tell_data_changed(&self) {
        let _ = self.evaluate(&core::data_changed_call()).await;
    }

    /// Lays the page out at `width` × `height` CSS pixels, the size of the showing view.
    pub fn resize(&self, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if self.inner.size.replace(size) == size {
            return;
        }
        if let Some(engine) = self.inner.engine.borrow().as_ref() {
            engine.resize(size.0, size.1);
        }
    }

    /// Whether pictures leave clear what the page does not paint, so what is under it shows, as
    /// `mac/html_page.rs` has it.
    pub fn set_clear(&self, clear: bool) {
        if self.inner.clear.replace(clear) == clear {
            return;
        }
        if let Some(engine) = self.inner.engine.borrow().as_ref() {
            engine.set_clear(clear);
        }
    }

    /// Snapshots the page at one pixel per CSS pixel.
    pub async fn picture(&self) -> Result<Picture, HostError> {
        let engine = self.inner.engine.borrow().clone();
        match engine {
            Some(engine) => engine
                .snapshot()
                .await
                .map_err(|why| HostError::of(NR_HOST_NO_PICTURE, &why)),
            None => Err(HostError::of(NR_HOST_NOT_LOADED, "")),
        }
    }

    /// What the page shows, once it drew something since the last time: it waits for as long as
    /// the page is still. None at once where the system does not say when a page drew, for the
    /// caller to ask for a `picture` when it likes.
    pub async fn next_drawing(&self) -> Option<Drawing> {
        let engine = self.inner.engine.borrow().clone()?;
        engine.next_drawing().await
    }

    /// Forwards a pointer or key event to the page.
    pub fn input(&self, input: &Input) {
        if let Some(engine) = self.inner.engine.borrow().as_ref() {
            engine.input(input);
        }
    }
}

impl Drop for HtmlPage {
    fn drop(&mut self) {
        if let Some(engine) = self.inner.engine.borrow_mut().take() {
            engine.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_posts_through_the_top_document() {
        let script = bridge_script("null");
        assert!(script.contains("window.__nrPost = function (message)"));
        assert!(script.contains("window.top.__nrSend(text)"));
    }
}
