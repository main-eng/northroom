//! Runs a drive HTML file as a live page in the system web view, the way a browser would. Its
//! scripts run and its folder (with subfolders) is served over the page host's scheme. Nothing
//! outside that folder is served, network requests are blocked and logged, and the page keeps no
//! state between openings. The core decides what is served, where the page may navigate, what
//! autoplays and what happens when its process ends (`core/src/page/host`); this module builds the
//! web view and carries those decisions out.

use super::web::{self, Files, WebEvent, WebEvents};
use crate::core::{self, HostError, HostLog};
use northroom_core::page::host::ffi::NR_HOST_PAGE_FAILED;
use objc2::rc::Retained;
use objc2_foundation::{NSURLRequest, NSURLRequestCachePolicy};
use objc2_web_kit::WKWebView;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// A page in no window is hidden, and WebKit gives it no frames to animate in. This gives it
/// frames of its own, and tells what observes an element's size when the page's changes, which
/// waits for a frame too. What its styles animate stands still without frames as well: it is
/// put at its end when that is soon, as a person would see it, and else is moved on by the clock.
const UNSEEN: &str = r#"(() => {
    window.requestAnimationFrame = (draw) => setTimeout(() => draw(performance.now()), 16);
    window.cancelAnimationFrame = (frame) => clearTimeout(frame);
    Object.defineProperty(document, 'hidden', { get: () => false });
    Object.defineProperty(document, 'visibilityState', { get: () => 'visible' });
    const watched = new Set();
    window.ResizeObserver = class {
        #tell; #on = new Set();
        constructor(tell) { this.#tell = tell; }
        observe(element) { this.#on.add(element); watched.add(this); setTimeout(() => this.look(), 0); }
        unobserve(element) { this.#on.delete(element); }
        disconnect() { this.#on.clear(); watched.delete(this); }
        look() {
            const seen = [...this.#on].map((target) => {
                const around = getComputedStyle(target);
                const pads = (...sides) => sides.reduce((sum, side) => sum + (parseFloat(around['padding' + side]) || 0), 0);
                const width = target.clientWidth - pads('Left', 'Right');
                const height = target.clientHeight - pads('Top', 'Bottom');
                const size = [{ inlineSize: width, blockSize: height }];
                return { target, contentRect: { x: 0, y: 0, top: 0, left: 0, width, height, right: width, bottom: height },
                    contentBoxSize: size, borderBoxSize: size, devicePixelContentBoxSize: size };
            });
            if (seen.length) this.#tell(seen, this);
        }
    };
    addEventListener('resize', () => watched.forEach((one) => one.look()));
    const begun = new WeakMap();
    setInterval(() => {
        for (const one of document.getAnimations()) {
            if (one.playState !== 'running') continue;
            if (!begun.has(one)) begun.set(one, performance.now());
            if (one.effect.getComputedTiming().endTime <= 2000) one.finish();
            else one.currentTime = performance.now() - begun.get(one);
        }
    }, 16);
})()"#;

type Loaded = dyn Fn(Option<HostError>);
type Hears = dyn Fn(&str);

struct Inner {
    files: Rc<Files>,
    web_view: Retained<WKWebView>,
    events: Retained<WebEvents>,
    started: Cell<bool>,
    /// Called when the page loads, with the error if loading failed.
    on_loaded: RefCell<Option<Box<Loaded>>>,
    /// Called with each message the page posts.
    on_said: RefCell<Option<Box<Hears>>>,
}

impl Inner {
    fn loaded(&self, result: Option<HostError>) {
        self.web_view.setAlphaValue(1.0);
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
        if self.started.get() {
            let request = NSURLRequest::requestWithURL_cachePolicy_timeoutInterval(
                &self.files.entry(),
                NSURLRequestCachePolicy::ReloadIgnoringLocalAndRemoteCacheData,
                60.0,
            );
            // SAFETY: plain WebKit calls on the main thread.
            unsafe { self.web_view.loadRequest(&request) };
        }
    }
}

pub struct HtmlPage {
    inner: Rc<Inner>,
    /// The HTML file, and below it the folder it is served from.
    pub file: PathBuf,
    pub folder: PathBuf,
}

impl HtmlPage {
    /// The page of `file` as it is shown in a window.
    pub fn new(file: &Path) -> Self {
        let host = core::HostCore::page(&file.to_string_lossy());
        Self::on(host, file, &[core::page_errors_script()])
    }

    /// The page of `file` for pictures of it only: it is in no window (`UNSEEN`). Give it a size
    /// (`resize`) before it is started.
    pub fn unseen(file: &Path, look: core::Look) -> Self {
        let host = core::HostCore::look(&file.to_string_lossy(), look);
        Self::on(host, file, &[core::page_errors_script(), UNSEEN.to_owned()])
    }

    fn on(host: Arc<core::HostCore>, file: &Path, scripts: &[String]) -> Self {
        let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let files = Files::new(host);
        let events = WebEvents::new(files.clone());
        // Record script errors in the host log.
        let configuration = web::configuration(&files, scripts, &events);
        let web_view = web::web_view(
            &configuration,
            super::pixels::rect(0.0, 0.0, 0.0, 0.0),
            &events,
        );
        // Transparent until the page loads, so the parent view's background shows instead of a
        // blank page. Use alpha, not `hidden`: WebKit does not render a hidden view's page.
        web_view.setAlphaValue(0.0);
        let inner = Rc::new(Inner {
            files,
            web_view,
            events,
            started: Cell::new(false),
            on_loaded: RefCell::new(None),
            on_said: RefCell::new(None),
        });
        let weak: Weak<Inner> = Rc::downgrade(&inner);
        inner.events.set_handler(move |event| {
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
        });
        Self {
            inner,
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

    /// Blocks the network, then loads the page.
    pub async fn start(&self) {
        if self.inner.started.replace(true) {
            return;
        }
        match web::network_block().await {
            Err(error) => self.inner.loaded(Some(error)),
            Ok(list) => {
                // SAFETY: plain WebKit calls on the main thread.
                unsafe {
                    self.inner
                        .web_view
                        .configuration()
                        .userContentController()
                        .addContentRuleList(&list)
                };
                web::load(&self.inner.web_view, &self.inner.files.entry());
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

    pub fn web_view(&self) -> &WKWebView {
        &self.inner.web_view
    }

    /// The web view as a raw AppKit pointer, for a window that embeds it in its own views.
    pub fn view(&self) -> *mut std::ffi::c_void {
        Retained::as_ptr(&self.inner.web_view).cast_mut().cast()
    }

    /// Sizes the page, in points, for one that is not in a window that does.
    pub fn resize(&self, width: f64, height: f64) {
        let size = super::pixels::rect(0.0, 0.0, width, height).size;
        self.inner.web_view.setFrameSize(size);
    }

    /// Draws the page `scale` times as large, as the window it is in is: its own points, and so
    /// how it is laid out, stay as they are.
    pub fn draw_at(&self, scale: f64) {
        // SAFETY: plain WebKit calls on the main thread.
        unsafe {
            if self.inner.web_view.pageZoom() != scale {
                self.inner.web_view.setPageZoom(scale);
            }
        }
    }

    /// Whether the web view leaves clear what the page does not paint, so what is under it shows.
    /// The switch is WebKit's `drawsBackground`, which has no public name; without it the view
    /// stays opaque.
    pub fn set_clear(&self, clear: bool) {
        let draws = objc2::sel!(_setDrawsBackground:);
        // SAFETY: plain WebKit calls on the main thread; the switch takes a `BOOL`.
        unsafe {
            let has: bool = objc2::msg_send![&self.inner.web_view, respondsToSelector: draws];
            if has {
                let _: () = objc2::msg_send![&self.inner.web_view, _setDrawsBackground: !clear];
            }
        }
    }

    /// WebKit composites separately from GPUI. Ask it for the visible viewport
    /// only when a check captures the window, never on a normal render pass.
    pub fn snapshot(&self) -> crate::run::Promise<Option<crate::Picture>> {
        web::snapshot(&self.inner.web_view)
    }

    /// Restores the saved position before the first frame shown by the shell.
    pub async fn first_paint(&self, scroll: f64) {
        let _ = web::first_paint(&self.inner.web_view, scroll).await;
    }

    /// Evaluates `script` in the page.
    pub async fn evaluate(&self, script: &str) -> web::Said {
        web::evaluate(&self.inner.web_view, script).await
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
}
