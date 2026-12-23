//! A web tab's web view (ADR-0028): a page from the web, with the network, sealed from the drive
//! and from the app. It is the live page's opposite (`HtmlPage`), and shares none of its parts:
//!
//! - its configuration is its own, with no URL scheme handler, so `nr:` (the page host's
//!   scheme, which every live page's configuration answers) loads nothing here;
//! - it has no user script and no script message handler: no `window.__nr`, no `__nrPost`, no
//!   `webkit.messageHandlers.nr`, and nothing of the app runs in its pages;
//! - its website data store is the one web tabs share (`web::STORE`), which persists so a site
//!   stays signed in, and which no live page has: each of those has a store of its own that is
//!   thrown away, and WebKit never runs pages of two stores in one web content process;
//! - every navigation is the core's to allow (`web::go`), which follows only the web's schemes
//!   and refuses `file:`, `nr:` and every other.
//!
//! What a page asks of the app arrives as `TabEvent`s, one main-thread turn after WebKit asks,
//! so a handler is never run inside the shell's own update. So does every change of what it
//! shows (`WATCHED`), as WebKit makes it: nothing asks the page on a timer. What a page asks the
//! person (`alert`, `confirm`, `prompt`) waits with its tab until the shell answers it
//! (`WebTab::question`), and is cancelled when the tab closes first. A page that opens a window gets a
//! tab with a web view made from the configuration WebKit gives (`TabEvent::Opens`), so it keeps
//! its opener, as a sign-in's window needs. A file the person picks for a page to upload comes
//! from the system's open panel; a download goes to the Downloads folder (`web::download_path`)
//! marked as a download from the web, so the system checks it before it first opens.

use super::web::{self, Said, main_thread};
use crate::run::{Once, Promise, promise};
use block2::{DynBlock, RcBlock};
use northroom_core::web::ffi as core;
use northroom_core::web::question::{Question, Wants};
use northroom_core::web::{Go, TAB_WEB};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSEventModifierFlags, NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{
    NSArray, NSBundle, NSDictionary, NSError, NSHTTPURLResponse, NSObjectProtocol, NSString, NSURL,
    NSURLResponse, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKDownloadDelegate, WKFindConfiguration, WKFindResult, WKFrameInfo,
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType, WKOpenPanelParameters,
    WKUIDelegate, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;

/// What the seal lets a page reach, asked in the page's own world as its scripts would ask
/// (`WebTab::evaluate_async`): the app's bridge (`__nrPost`, `webkit.messageHandlers.nr`), a
/// live page's data (`__nr`), the page host's scheme and the drive's files. Each answer is
/// what the page got, so a page that reached any of them says so. The seal's test and a
/// check's `webprobe` ask it.
pub const SEAL_PROBE: &str = r#"
    const reach = async (address) => {
        try { const response = await fetch(address); return 'reached ' + response.status; }
        catch (error) { return 'refused'; }
    };
    const handlers = window.webkit && window.webkit.messageHandlers;
    return JSON.stringify({
        href: location.href,
        title: document.title,
        agent: navigator.userAgent,
        bridge: typeof window.__nrPost,
        pageData: typeof window.__nr,
        handler: handlers ? typeof handlers.nr : 'undefined',
        scheme: await reach('nr://files/index.html'),
        drive: await reach('file:///etc/hosts'),
    });
"#;

/// What a web tab's page asks of the app, or tells it.
pub enum TabEvent {
    /// What it shows may have changed: its address, title, history or loading, or the page
    /// asked for last failed (`shown`).
    Changed,
    /// The page asks the person something, or no longer does (`WebTab::question`).
    Asks,
    /// The page opens a page of its own (a link to a new window, `window.open` at a press): a
    /// tab for it, whose web view WebKit is already loading.
    Opens(WebTab),
    /// A link ⌘-pressed or pressed with the middle button: its address, for a tab behind.
    OpensBehind(String),
    /// The page closed itself (`window.close()`).
    Closes,
    /// A press on a mail, phone or FaceTime link: its address, for the system's app.
    System(String),
    /// A download was written here.
    Downloaded(PathBuf),
    /// A download failed, with the system's words for why.
    DownloadFailed(String),
}

/// What a web tab's page shows now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub address: String,
    pub title: String,
    pub back: bool,
    pub forward: bool,
    pub loading: bool,
    /// How much of the page has loaded, 0 to 1.
    pub progress: f64,
    /// The page asked for last did not load: the rest is the page's before it, or nothing.
    pub failed: Option<Failed>,
}

/// A page that did not load: its address, and the system's words for why.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub address: String,
    pub why: String,
}

/// The most UTF-16 units of a page's words that are taken: a page can say any amount, and what
/// it says is set and drawn on the thread that draws the window.
const SAID_MOST: usize = 4_000;

/// What a page says in `text`, cut to `SAID_MOST`. Half a surrogate pair, which a page's script
/// can say and `NSString`'s UTF-8 can't, is one mark for a missing character.
fn said(text: &NSString) -> String {
    let mut units: Vec<u16> = (0..text.length().min(SAID_MOST))
        .map(|at| text.characterAtIndex(at))
        .collect();
    let halved = units.len() < text.length()
        && (units.last()).is_some_and(|unit| (0xD800..0xDC00).contains(unit));
    if halved {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

type Handler = Rc<RefCell<Option<Box<dyn Fn(TabEvent)>>>>;

thread_local! {
    /// Events waiting for the next main-thread turn, each with its tab's handler.
    static WAITING: RefCell<Vec<(Handler, TabEvent)>> = const { RefCell::new(Vec::new()) };
    /// Downloads under way, with the delegate that writes each, kept until each ends even when
    /// its tab closes first.
    static DOWNLOADS: RefCell<Vec<(Retained<AnyObject>, Retained<TabDelegate>)>> =
        const { RefCell::new(Vec::new()) };
}

/// The properties of a web view that `Shown` is read from, each of which WebKit tells the
/// changes of, whoever makes them: a load, a link, or the page's own script.
const WATCHED: [&str; 6] = [
    "URL",
    "title",
    "canGoBack",
    "canGoForward",
    "loading",
    "estimatedProgress",
];

/// Hands `event` to `handler` on the next main-thread turn. A change told while the one before
/// it still waits is one change.
fn tell(handler: &Handler, event: TabEvent) {
    let first = WAITING.with(|waiting| {
        let mut waiting = waiting.borrow_mut();
        let last = waiting.iter().rev().find(|(to, _)| Rc::ptr_eq(to, handler));
        if matches!(event, TabEvent::Changed) && matches!(last, Some((_, TabEvent::Changed))) {
            return false;
        }
        waiting.push((handler.clone(), event));
        waiting.len() == 1
    });
    if first {
        dispatch2::DispatchQueue::main().exec_async(deliver);
    }
}

fn deliver() {
    let waiting = WAITING.with(|waiting| std::mem::take(&mut *waiting.borrow_mut()));
    for (handler, event) in waiting {
        if let Some(handler) = handler.borrow().as_ref() {
            handler(event);
        }
    }
}

/// Where WebKit waits for the answer to something a page asked. It must be answered, once.
enum Answer {
    Read(RcBlock<dyn Fn()>),
    YesOrNo(RcBlock<dyn Fn(Bool)>),
    Words(RcBlock<dyn Fn(*mut NSString)>),
}

/// Something a page asked, until it is answered. Let go unanswered, as when its tab closes, it
/// is cancelled.
struct Waits {
    question: Question,
    answer: Option<Answer>,
}

impl Waits {
    /// Answers with what was `said`: the words typed, or any for a yes; `None` cancels it.
    fn answer(&mut self, said: Option<&str>) {
        match self.answer.take() {
            Some(Answer::Read(done)) => done.call(()),
            Some(Answer::YesOrNo(done)) => done.call((Bool::new(said.is_some()),)),
            Some(Answer::Words(done)) => {
                let words = said.map(NSString::from_str);
                let words = words.as_ref();
                done.call((words.map_or(std::ptr::null_mut(), |words| {
                    Retained::as_ptr(words).cast_mut()
                }),));
            }
            None => {}
        }
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        self.answer(None);
    }
}

pub struct TabIvars {
    handler: Handler,
    /// What the page asked and is not yet answered, in the order it asked, and how many it
    /// has asked in all.
    asks: RefCell<VecDeque<Waits>>,
    asked: Cell<u64>,
    /// Why the page asked for last did not load, until another is.
    failed: RefCell<Option<Failed>>,
    /// Where each download under way is written, by the download.
    writing: RefCell<HashMap<usize, (PathBuf, String)>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "NRWebhostTabDelegate"]
    #[ivars = TabIvars]
    pub struct TabDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for TabDelegate {}

    // SAFETY: the signatures are WKNavigationDelegate's.
    unsafe impl WKNavigationDelegate for TabDelegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            _web_view: &WKWebView,
            action: &WKNavigationAction,
            decision: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            decision.call((self.policy(action),));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _web_view: &WKWebView,
            response: &WKNavigationResponse,
            decision: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            decision.call((response_policy(response),));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_downloads(
            &self,
            _web_view: &WKWebView,
            _action: &WKNavigationAction,
            download: &AnyObject,
        ) {
            self.write(download);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_downloads(
            &self,
            _web_view: &WKWebView,
            _response: &WKNavigationResponse,
            download: &AnyObject,
        ) {
            self.write(download);
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.fails(None);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.failure(error);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_early(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.failure(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn ended(&self, web_view: &WKWebView) {
            self.cancel_asks();
            // SAFETY: plain WebKit calls on the main thread.
            unsafe { web_view.reload() };
        }
    }

    // SAFETY: the signature is NSObject's (NSKeyValueObserving).
    impl TabDelegate {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observed(
            &self,
            _path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSString, AnyObject>>,
            _context: *mut std::ffi::c_void,
        ) {
            self.say(TabEvent::Changed);
        }
    }

    // SAFETY: the signatures are WKUIDelegate's.
    unsafe impl WKUIDelegate for TabDelegate {
        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn says(
            &self,
            _web_view: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            read: &DynBlock<dyn Fn()>,
        ) {
            self.ask(Wants::Nothing, message, None, frame, Answer::Read(read.copy()));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirms(
            &self,
            _web_view: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            answered: &DynBlock<dyn Fn(Bool)>,
        ) {
            let answer = Answer::YesOrNo(answered.copy());
            self.ask(Wants::YesOrNo, message, None, frame, answer);
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompts(
            &self,
            _web_view: &WKWebView,
            message: &NSString,
            given: Option<&NSString>,
            frame: &WKFrameInfo,
            answered: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            self.ask(Wants::Words, message, given, frame, Answer::Words(answered.copy()));
        }

        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create(
            &self,
            _web_view: &WKWebView,
            configuration: &WKWebViewConfiguration,
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            let opened = WebTab::with(configuration);
            let view = opened.inner.web_view.clone();
            self.say(TabEvent::Opens(opened));
            Some(view)
        }

        #[unsafe(method(webViewDidClose:))]
        fn closed(&self, _web_view: &WKWebView) {
            self.say(TabEvent::Closes);
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn open_panel(
            &self,
            web_view: &WKWebView,
            parameters: &WKOpenPanelParameters,
            _frame: &WKFrameInfo,
            chosen: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            pick_files(web_view, parameters, chosen.copy());
        }
    }

    // SAFETY: the signatures are WKDownloadDelegate's.
    unsafe impl WKDownloadDelegate for TabDelegate {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn destination(
            &self,
            download: &AnyObject,
            _response: &NSURLResponse,
            suggested: &NSString,
            decided: &DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let path = core::web_download_path(&suggested.to_string());
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            // SAFETY: a live `WKDownload`, on the main thread; its request may be nil.
            let request: Option<Retained<objc2_foundation::NSURLRequest>> =
                unsafe { msg_send![download, originalRequest] };
            let from = request
                .and_then(|request| request.URL())
                .and_then(|url| url.absoluteString())
                .map(|text| text.to_string())
                .unwrap_or_default();
            self.ivars()
                .writing
                .borrow_mut()
                .insert(key_of(download), (path, from));
            decided.call((Retained::as_ptr(&url).cast_mut(),));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_finished(&self, download: &AnyObject) {
            let written = self.ivars().writing.borrow_mut().remove(&key_of(download));
            if let Some((path, from)) = written {
                quarantine(&path, &from);
                self.say(TabEvent::Downloaded(path));
            }
            let _ = DOWNLOADS.try_with(|all| {
                all.borrow_mut()
                    .retain(|(held, _)| !std::ptr::eq(&**held, download))
            });
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(
            &self,
            download: &AnyObject,
            error: &NSError,
            _resume: Option<&objc2_foundation::NSData>,
        ) {
            self.ivars().writing.borrow_mut().remove(&key_of(download));
            self.say(TabEvent::DownloadFailed(
                error.localizedDescription().to_string(),
            ));
            let _ = DOWNLOADS.try_with(|all| {
                all.borrow_mut()
                    .retain(|(held, _)| !std::ptr::eq(&**held, download))
            });
        }
    }
);

/// A download's key while it is under way: its address.
fn key_of(download: &AnyObject) -> usize {
    std::ptr::from_ref(download) as usize
}

impl TabDelegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc(main_thread()).set_ivars(TabIvars {
            handler: Rc::new(RefCell::new(None)),
            asks: RefCell::new(VecDeque::new()),
            asked: Cell::new(0),
            failed: RefCell::new(None),
            writing: RefCell::new(HashMap::new()),
        });
        // SAFETY: NSObject's designated initialiser.
        unsafe { msg_send![super(this), init] }
    }

    fn say(&self, event: TabEvent) {
        tell(&self.ivars().handler, event);
    }

    /// The page's `frame` asks the person `message`, which waits for its `answer`.
    fn ask(
        &self,
        wants: Wants,
        message: &NSString,
        given: Option<&NSString>,
        frame: &WKFrameInfo,
        answer: Answer,
    ) {
        let ivars = self.ivars();
        ivars.asked.set(ivars.asked.get() + 1);
        // SAFETY: a live frame, on the main thread.
        let site = unsafe { frame.securityOrigin().host() }.to_string();
        ivars.asks.borrow_mut().push_back(Waits {
            question: Question {
                number: ivars.asked.get(),
                wants,
                site,
                words: said(message),
                given: given.map(said).unwrap_or_default(),
                typed: false,
            },
            answer: Some(answer),
        });
        self.say(TabEvent::Asks);
    }

    /// Whatever the page asked is cancelled: the page is going, or has gone.
    fn cancel_asks(&self) {
        let gone = std::mem::take(&mut *self.ivars().asks.borrow_mut());
        if !gone.is_empty() {
            drop(gone);
            self.say(TabEvent::Asks);
        }
    }

    /// What the web view does with `action`, as the core decides (`web::go`). A link pressed
    /// with ⌘ or the middle button opens behind instead, as in a browser.
    fn policy(&self, action: &WKNavigationAction) -> WKNavigationActionPolicy {
        // SAFETY: a live navigation action, on the main thread.
        let (address, main_frame, pressed, behind, download) = unsafe {
            let address = action
                .request()
                .URL()
                .and_then(|url| url.absoluteString())
                .map(|text| text.to_string())
                .unwrap_or_default();
            let pressed = action.navigationType() == WKNavigationType::LinkActivated;
            let behind = pressed
                && (action
                    .modifierFlags()
                    .contains(NSEventModifierFlags::Command)
                    || action.buttonNumber() == 2);
            (
                address,
                action.targetFrame().is_none_or(|frame| frame.isMainFrame()),
                pressed,
                behind,
                action.shouldPerformDownload(),
            )
        };
        match core::web_go(&address, main_frame, pressed) {
            Go::Load if download => WKNavigationActionPolicy::Download,
            Go::Load if behind => {
                self.say(TabEvent::OpensBehind(address));
                WKNavigationActionPolicy::Cancel
            }
            Go::Load => WKNavigationActionPolicy::Allow,
            Go::System => {
                self.say(TabEvent::System(address));
                WKNavigationActionPolicy::Cancel
            }
            Go::Refuse => {
                crate::core::trace(|| format!("web tab refused {address}"));
                WKNavigationActionPolicy::Cancel
            }
        }
    }

    /// `download` is written by this delegate, and kept until it ends.
    fn write(&self, download: &AnyObject) {
        // SAFETY: a live `WKDownload`, on the main thread; it holds its delegate weakly, so the
        // delegate is kept here until the download ends.
        let _: () = unsafe { msg_send![download, setDelegate: self] };
        DOWNLOADS.with(|all| all.borrow_mut().push((download.retain(), self.retain())));
    }

    /// The page asked for last did not load (`failed`), or another is asked for.
    fn fails(&self, failed: Option<Failed>) {
        self.ivars().failed.replace(failed);
        self.say(TabEvent::Changed);
    }

    fn failure(&self, error: &NSError) {
        if !quiet(error) {
            self.fails(Some(Failed {
                address: failing_address(error).unwrap_or_default(),
                why: error.localizedDescription().to_string(),
            }));
        }
    }
}

/// The address of the load that `error` ended: the web view shows its last page's again by then.
fn failing_address(error: &NSError) -> Option<String> {
    // `NSURLErrorFailingURLErrorKey`.
    let address = error
        .userInfo()
        .objectForKey(ns_string!("NSErrorFailingURLKey"))?;
    let address = address.downcast::<NSURL>().ok()?.absoluteString()?;
    Some(address.to_string())
}

/// Whether `error` is no failure of the page: a load given up for another (a reload, a link
/// pressed while loading), or one the policy stopped to download it or refuse it.
fn quiet(error: &NSError) -> bool {
    /// `NSURLErrorCancelled`.
    const CANCELLED: isize = -999;
    /// `WebKitErrorFrameLoadInterruptedByPolicyChange`, and a load a plug-in took.
    const INTERRUPTED: [isize; 2] = [102, 204];
    let domain = error.domain().to_string();
    (domain == "NSURLErrorDomain" && error.code() == CANCELLED)
        || (domain == "WebKitErrorDomain" && INTERRUPTED.contains(&error.code()))
}

/// Whether a response is shown or downloaded (`web::downloads`). Only the main frame's is
/// downloaded, so a page can't drop files by a frame the person never asked for.
fn response_policy(response: &WKNavigationResponse) -> WKNavigationResponsePolicy {
    // SAFETY: a live response, on the main thread.
    let (main, shows, disposition) = unsafe {
        let disposition = response
            .response()
            .downcast::<NSHTTPURLResponse>()
            .ok()
            .and_then(|http| http.valueForHTTPHeaderField(ns_string!("Content-Disposition")))
            .map(|text| text.to_string())
            .unwrap_or_default();
        (
            response.isForMainFrame(),
            response.canShowMIMEType(),
            disposition,
        )
    };
    if main && core::web_downloads(shows, &disposition) {
        WKNavigationResponsePolicy::Download
    } else {
        WKNavigationResponsePolicy::Allow
    }
}

/// Marks the download at `path`, fetched from `from`, as one from the web, as Safari marks
/// one: the system then checks it before it first opens, as it does any app's download.
fn quarantine(path: &std::path::Path, from: &str) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let keys = [
        ns_string!("LSQuarantineAgentName"),
        ns_string!("LSQuarantineType"),
        ns_string!("LSQuarantineDataURL"),
    ];
    let agent = NSString::from_str("Northroom");
    let kind = NSString::from_str("LSQuarantineTypeWebDownload");
    let data = NSURL::URLWithString(&NSString::from_str(from));
    let mut values: Vec<&AnyObject> = vec![&agent, &kind];
    if let Some(data) = &data {
        values.push(data);
    }
    let properties =
        NSDictionary::<NSString, AnyObject>::from_slices(&keys[..values.len()], &values);
    // SAFETY: a file URL and a dictionary of the keys Launch Services reads, on the main thread.
    let set: bool = unsafe {
        msg_send![&*url, setResourceValue: &*properties, forKey: ns_string!("NSURLQuarantinePropertiesKey"), error: std::ptr::null_mut::<*mut NSError>()]
    };
    if !set {
        crate::core::trace(|| format!("the download {} was not marked as one", path.display()));
    }
}

/// The system's open panel for a page's file field, over the window, calling `chosen` with
/// the files picked or nothing.
fn pick_files(
    web_view: &WKWebView,
    parameters: &WKOpenPanelParameters,
    chosen: RcBlock<dyn Fn(*mut NSArray<NSURL>)>,
) {
    let main = main_thread();
    let panel = NSOpenPanel::openPanel(main);
    // SAFETY: plain AppKit and WebKit calls on the main thread.
    unsafe {
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(parameters.allowsDirectories());
        panel.setAllowsMultipleSelection(parameters.allowsMultipleSelection());
    }
    let answered = panel.clone();
    let done = RcBlock::new(move |response: isize| {
        let urls = (response == NSModalResponseOK).then(|| answered.URLs());
        chosen.call((urls.map_or(std::ptr::null_mut(), |urls| {
            Retained::as_ptr(&urls).cast_mut()
        }),));
    });
    match web_view.window() {
        Some(window) => panel.beginSheetModalForWindow_completionHandler(&window, &done),
        None => {
            let response = panel.runModal();
            done.call((response,));
        }
    }
}

/// `id` as an `NSUUID`, made from its text: objc2's `NSUUID::from_bytes` fails its own check of
/// the message's types in a debug build.
fn uuid(id: [u8; 16]) -> Retained<NSUUID> {
    let hex: String = id.iter().map(|byte| format!("{byte:02X}")).collect();
    let text = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    NSUUID::initWithUUIDString(NSUUID::alloc(), &NSString::from_str(&text))
        .expect("sixteen bytes are a UUID")
}

/// The bytes of `uuid`, read from its text (`uuid`).
fn bytes_of(uuid: &NSUUID) -> Option<[u8; 16]> {
    let hex: String = uuid.UUIDString().to_string().replace('-', "");
    let mut bytes = [0; 16];
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

/// The version of the system's Safari, as its bundle says (`web::agent`).
fn safari_version() -> Option<String> {
    let bundle = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))?;
    bundle
        .objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))?
        .downcast::<NSString>()
        .ok()
        .map(|version| version.to_string())
}

/// A web tab's configuration: the store web tabs share (`store`; WebKit's own throwaway store
/// in a check), its name as Safari's, the web tab's media and window rules, and nothing else.
/// No scheme handler, script or message handler is ever added to it.
fn configuration(store: Option<[u8; 16]>) -> Retained<WKWebViewConfiguration> {
    let main = main_thread();
    // SAFETY: plain WebKit calls on the main thread.
    unsafe {
        let configuration = WKWebViewConfiguration::new(main);
        let data = match store {
            Some(id) => WKWebsiteDataStore::dataStoreForIdentifier(&uuid(id), main),
            None => WKWebsiteDataStore::nonPersistentDataStore(main),
        };
        configuration.setWebsiteDataStore(&data);
        let agent = core::web_agent(safari_version().as_deref());
        configuration.setApplicationNameForUserAgent(Some(&NSString::from_str(&agent)));
        configuration.setUpgradeKnownHostsToHTTPS(true);
        let mut needs_action = WKAudiovisualMediaTypes::empty();
        if !TAB_WEB.video_plays_alone {
            needs_action |= WKAudiovisualMediaTypes::Video;
        }
        if !TAB_WEB.sound_plays_alone {
            needs_action |= WKAudiovisualMediaTypes::Audio;
        }
        configuration.setMediaTypesRequiringUserActionForPlayback(needs_action);
        configuration.setAllowsAirPlayForMediaPlayback(TAB_WEB.airplay);
        let preferences = configuration.preferences();
        preferences.setJavaScriptCanOpenWindowsAutomatically(TAB_WEB.opens_windows);
        preferences.setElementFullscreenEnabled(TAB_WEB.fullscreen);
        preferences.setFraudulentWebsiteWarningEnabled(true);
        configuration
    }
}

struct Inner {
    web_view: Retained<WKWebView>,
    delegate: Retained<TabDelegate>,
    /// How close the person has the page, and how large the window it is in is drawn.
    zoom: Cell<f64>,
    drawn_at: Cell<f64>,
}

impl Inner {
    /// Has the delegate told every change of what the web view shows (`WATCHED`).
    fn watch(&self) {
        for path in WATCHED {
            let path = NSString::from_str(path);
            // SAFETY: a live web view and its observer, which `Drop` takes off again; no
            // options (0) and no context.
            let _: () = unsafe {
                msg_send![
                    &*self.web_view,
                    addObserver: &*self.delegate,
                    forKeyPath: &*path,
                    options: 0_usize,
                    context: std::ptr::null_mut::<std::ffi::c_void>()
                ]
            };
        }
    }
}

impl Drop for Inner {
    /// WebKit may hold the web view longer than the tab: it tells nobody any more, and what its
    /// page still asks is cancelled.
    fn drop(&mut self) {
        for path in WATCHED {
            let path = NSString::from_str(path);
            // SAFETY: the observer `watch` put on this web view for this path.
            let _: () = unsafe {
                msg_send![&*self.web_view, removeObserver: &*self.delegate, forKeyPath: &*path]
            };
        }
        self.delegate.cancel_asks();
    }
}

/// A web tab's sealed web view. Cloning shares it.
#[derive(Clone)]
pub struct WebTab {
    inner: Rc<Inner>,
}

impl WebTab {
    /// A web tab's web view in the store web tabs share (`northroom_core::web::ffi::web_store`),
    /// showing nothing yet.
    pub fn new(store: Option<[u8; 16]>) -> Self {
        Self::with(&configuration(store))
    }

    /// A web view of `configuration`, with this tab's delegate: one a page opened, made from the
    /// configuration WebKit gave so it keeps its opener and its store.
    fn with(configuration: &WKWebViewConfiguration) -> Self {
        let delegate = TabDelegate::new();
        // SAFETY: plain WebKit calls on the main thread.
        let web_view = unsafe {
            let web_view = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main_thread()),
                super::pixels::rect(0.0, 0.0, 0.0, 0.0),
                configuration,
            );
            web_view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            web_view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            web_view.setAllowsBackForwardNavigationGestures(true);
            web_view.setAllowsMagnification(true);
            web::hold_at_ends(&web_view);
            web_view
        };
        let inner = Inner {
            web_view,
            delegate,
            zoom: Cell::new(1.0),
            drawn_at: Cell::new(1.0),
        };
        inner.watch();
        Self {
            inner: Rc::new(inner),
        }
    }

    /// Sends what the page asks and tells to `handler`, one main-thread turn later. It must
    /// hold its owner weakly, since the tab holds it.
    pub fn on_event(&self, handler: impl Fn(TabEvent) + 'static) {
        *self.inner.delegate.ivars().handler.borrow_mut() = Some(Box::new(handler));
    }

    /// The first thing the page asked that is not answered yet, which holds the page still.
    pub fn question(&self) -> Option<Question> {
        let asks = self.inner.delegate.ivars().asks.borrow();
        asks.front().map(|waits| waits.question.clone())
    }

    /// Answers the question with this `number` with what was `said`: the words typed, or any for
    /// a yes. `None` cancels it. Nothing when it no longer waits.
    pub fn answer(&self, number: u64, said: Option<&str>) {
        let asks = &self.inner.delegate.ivars().asks;
        let at = asks
            .borrow()
            .iter()
            .position(|waits| waits.question.number == number);
        // Taken off before it is answered: the page may ask again at once.
        let waits = at.and_then(|at| asks.borrow_mut().remove(at));
        if let Some(mut waits) = waits {
            waits.answer(said);
        }
    }

    /// The person typed `words` in the field of the question with this `number`, which holds
    /// them for whoever draws it next.
    pub fn typed(&self, number: u64, words: &str) {
        let mut asks = self.inner.delegate.ivars().asks.borrow_mut();
        let mut asked = asks.iter_mut().map(|waits| &mut waits.question);
        if let Some(question) = asked.find(|question| question.number == number) {
            (question.given, question.typed) = (words.to_owned(), true);
        }
    }

    /// Loads `address`, whatever the page still asks.
    pub fn load(&self, address: &str) {
        self.inner.delegate.cancel_asks();
        self.inner.delegate.fails(None);
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
            web::load(&self.inner.web_view, &url);
        }
    }

    /// What the page shows now.
    pub fn shown(&self) -> Shown {
        let view = &self.inner.web_view;
        // SAFETY: plain WebKit calls on the main thread.
        unsafe {
            Shown {
                address: view
                    .URL()
                    .and_then(|url| url.absoluteString())
                    .map(|text| text.to_string())
                    .unwrap_or_default(),
                title: view.title().map(|text| said(&text)).unwrap_or_default(),
                back: view.canGoBack(),
                forward: view.canGoForward(),
                loading: view.isLoading(),
                progress: view.estimatedProgress(),
                failed: self.inner.delegate.ivars().failed.borrow().clone(),
            }
        }
    }

    pub fn back(&self) {
        self.inner.delegate.cancel_asks();
        // SAFETY: plain WebKit calls on the main thread.
        unsafe { self.inner.web_view.goBack() };
    }

    pub fn forward(&self) {
        self.inner.delegate.cancel_asks();
        // SAFETY: plain WebKit calls on the main thread.
        unsafe { self.inner.web_view.goForward() };
    }

    pub fn reload(&self) {
        self.inner.delegate.cancel_asks();
        // SAFETY: plain WebKit calls on the main thread.
        unsafe { self.inner.web_view.reload() };
    }

    /// Stops loading: the page stays as far as it came.
    pub fn stop(&self) {
        // SAFETY: plain WebKit calls on the main thread.
        unsafe { self.inner.web_view.stopLoading() };
    }

    /// How close the person has the page; 1 as it is.
    pub fn zoom(&self) -> f64 {
        self.inner.zoom.get()
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.inner.zoom.set(zoom);
        self.draw();
    }

    /// Draws the page `scale` times as large, as the window it is in is, over how close it is.
    pub fn draw_at(&self, scale: f64) {
        if self.inner.drawn_at.replace(scale) != scale {
            self.draw();
        }
    }

    fn draw(&self) {
        let zoom = self.inner.zoom.get() * self.inner.drawn_at.get();
        // SAFETY: plain WebKit calls on the main thread.
        unsafe { self.inner.web_view.setPageZoom(zoom) };
    }

    /// Finds `text` in the page after the match shown, or before it (`backwards`), going round
    /// at the ends, whatever its case; resolves with whether it is anywhere.
    pub fn find(&self, text: &str, backwards: bool) -> Promise<bool> {
        let (resolver, found) = promise();
        let once = Once::new(resolver);
        let block = RcBlock::new(move |result: std::ptr::NonNull<WKFindResult>| {
            // SAFETY: WebKit passes a live result for this call.
            once.resolve(unsafe { result.as_ref().matchFound() });
        });
        // SAFETY: plain WebKit calls on the main thread; WebKit copies the block.
        unsafe {
            let configuration = WKFindConfiguration::new(main_thread());
            configuration.setBackwards(backwards);
            configuration.setCaseSensitive(false);
            configuration.setWraps(true);
            self.inner
                .web_view
                .findString_withConfiguration_completionHandler(
                    &NSString::from_str(text),
                    Some(&configuration),
                    &block,
                );
        }
        found
    }

    /// Runs `script` in the page's own world, as its scripts run, and resolves with its result.
    pub fn evaluate(&self, script: &str) -> Promise<Said> {
        web::evaluate(&self.inner.web_view, script)
    }

    /// Runs `body`, the body of an async function, in the page's own world, as its scripts run,
    /// and resolves with what it returns once its promise settles.
    pub fn evaluate_async(&self, body: &str) -> Promise<Said> {
        web::evaluate_async(&self.inner.web_view, body)
    }

    /// Whether the tab's website data store persists, and its identifier, for the seal's checks.
    pub fn store(&self) -> (bool, Option<[u8; 16]>) {
        // SAFETY: plain WebKit calls on the main thread.
        unsafe {
            let store = self.inner.web_view.configuration().websiteDataStore();
            (
                store.isPersistent(),
                store.identifier().and_then(|id| bytes_of(&id)),
            )
        }
    }

    pub fn web_view(&self) -> &WKWebView {
        &self.inner.web_view
    }

    /// The web view as a raw AppKit pointer, for a window that embeds it in its own views.
    pub fn view(&self) -> *mut std::ffi::c_void {
        Retained::as_ptr(&self.inner.web_view).cast_mut().cast()
    }

    /// A picture of what the web view shows, for a check that captures the window.
    pub fn snapshot(&self) -> Promise<Option<crate::Picture>> {
        web::snapshot(&self.inner.web_view)
    }

    /// Whether `other` is this tab.
    pub fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    /// Deletes the persistent website data store `id`, once no web view uses it; resolves with
    /// the system's words when it could not.
    pub fn forget_store(id: [u8; 16]) -> Promise<Option<String>> {
        let (resolver, done) = promise();
        let once = Once::new(resolver);
        let block = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: null or an error WebKit made, alive for this call.
            once.resolve(
                unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string()),
            );
        });
        // SAFETY: plain WebKit calls on the main thread; WebKit copies the block.
        unsafe {
            WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(
                &uuid(id),
                &block,
                main_thread(),
            );
        }
        done
    }
}
