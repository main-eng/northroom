import PhoneLink
import SwiftUI
import WebKit

/// What takes a live page's answers and changes: its web view.
@MainActor
protocol LiveAnswering: AnyObject {
    func take(_ piece: Fetched)
    func changed(reload: Bool)
}

/// A live page's web view, held without keeping it alive.
struct LiveViewHold {
    weak var view: LiveAnswering?
}

/// An HTML file of the computer's drive running as a live page (docs/phone-link.md, Live pages).
struct LivePageView: View {
    let page: LivePage
    @Environment(Phone.self) private var phone

    var body: some View {
        // A page the computer runs anew, after the link came back, is a new web view.
        LiveWebView(page: page, phone: phone).id(page.live)
    }
}

/// The web view of one live page: one more shell of the computer's page host. Every request for
/// the page's scheme goes to the computer, which answers it as it answers its own web views,
/// from the page's folder and nothing outside it, its databases included. What it runs first,
/// what it refuses, where it may go and what may play all came with the page: this carries them
/// out and holds no rule of its own.
@MainActor
final class LiveWeb: NSObject, LiveAnswering, WKNavigationDelegate {
    /// The name the page's scripts post to: `window.__nrPost(message)`, as on the computer.
    static let bridge = "nr"
    static let bridgeScript =
        "window.__nrPost = function (message) { window.webkit.messageHandlers.nr.postMessage(JSON.stringify(message)); };"

    let page: LivePage
    let webView: WKWebView
    private weak var phone: Phone?
    /// Takes WebKit's calls for this, which WebKit holds on to, without keeping this alive.
    private let forwarder: Forwarder
    /// The requests on their way, by the number they were passed to the computer with.
    private var requests: [Int: Request] = [:]
    private var numbered = 0
    /// Whether the block list is in place, before which nothing loads.
    private var guarded = false

    private struct Request {
        let task: any WKURLSchemeTask
        /// Whether the answer's status and headers came.
        var answered = false
        /// How much of the body came.
        var received = 0
    }

    init(page: LivePage, phone: Phone) {
        self.page = page
        self.phone = phone
        let forwarder = Forwarder()
        self.forwarder = forwarder
        let configuration = WKWebViewConfiguration()
        // Nothing the page keeps outlasts it, as on the computer.
        configuration.websiteDataStore = .nonPersistent()
        if let scheme = URL(string: page.entry)?.scheme {
            configuration.setURLSchemeHandler(forwarder, forURLScheme: scheme)
        }
        var needsAction: WKAudiovisualMediaTypes = []
        if !page.web.video { needsAction.insert(.video) }
        if !page.web.sound { needsAction.insert(.audio) }
        configuration.mediaTypesRequiringUserActionForPlayback = needsAction
        #if os(iOS)
            // A film that may not take the whole screen plays in the page.
            configuration.allowsInlineMediaPlayback = true
        #endif
        configuration.allowsAirPlayForMediaPlayback = page.web.airplay
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = page.web.windows
        configuration.preferences.isElementFullscreenEnabled = page.web.fullscreen
        let controller = configuration.userContentController
        for script in page.scripts + [LiveWeb.bridgeScript] {
            controller.addUserScript(
                WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        }
        controller.add(forwarder, name: LiveWeb.bridge)
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init()
        forwarder.web = self
        webView.navigationDelegate = self
        phone.answer(page.live, to: self)
        Task { await load() }
    }

    /// Compiles the computer's block list, then loads the page: nothing loads before every
    /// request the list blocks is refused, and a list that will not compile loads nothing.
    private func load() async {
        guard let list = await LiveWeb.blockList(page.rules), let entry = URL(string: page.entry) else {
            webView.loadHTMLString(LiveWeb.unopened, baseURL: nil)
            return
        }
        webView.configuration.userContentController.add(list)
        guarded = true
        webView.load(URLRequest(url: entry))
    }

    /// Loads the page again: as it was, or from its entry when nothing loaded, as after its first
    /// load failed. Nothing loads before the block list is in place.
    private func loadAgain() {
        guard guarded, let entry = URL(string: page.entry) else { return }
        if webView.url == nil {
            webView.load(URLRequest(url: entry))
        } else {
            webView.reload()
        }
    }

    /// The block list `rules` names, compiled once and kept under its name.
    private static func blockList(_ rules: LivePage.Rules) async -> WKContentRuleList? {
        guard let store = WKContentRuleListStore.default() else { return nil }
        if let kept = try? await store.contentRuleList(forIdentifier: rules.name) {
            return kept
        }
        return try? await store.compileContentRuleList(
            forIdentifier: rules.name, encodedContentRuleList: rules.list)
    }

    private static let unopened =
        "<meta name='viewport' content='width=device-width'><p style='font: -apple-system-body; color: gray; text-align: center; margin-top: 40vh'>This page couldn’t be opened.</p>"

    /// Lets go of the page as it leaves the screen. Its requests on their way are dropped, not
    /// ended: WebKit stops them with the web view, and a task it stopped takes no more.
    func close() {
        forwarder.web = nil
        requests.removeAll()
        webView.stopLoading()
        webView.configuration.userContentController.removeScriptMessageHandler(forName: LiveWeb.bridge)
    }

    // MARK: Requests

    /// Passes a request of the web view to the computer.
    fileprivate func start(_ task: any WKURLSchemeTask) {
        numbered += 1
        requests[numbered] = Request(task: task)
        phone?.fetch(
            page.live, request: numbered, url: task.request.url?.absoluteString ?? "",
            range: task.request.value(forHTTPHeaderField: "Range"))
    }

    /// The web view no longer wants `task`: what comes for it is dropped, as WebKit takes
    /// nothing more for a task it stopped.
    fileprivate func stop(_ task: any WKURLSchemeTask) {
        let stopped = ObjectIdentifier(task as AnyObject)
        requests = requests.filter { ObjectIdentifier($0.value.task as AnyObject) != stopped }
    }

    /// A piece of an answer came: its status and headers when it is the first, then bytes of its
    /// body. The next piece is asked for, or the answer is whole.
    func take(_ piece: Fetched) {
        guard var request = requests[piece.request] else { return }
        let task = request.task
        if !request.answered {
            guard let status = piece.status, status != LiveWeb.gone, let url = task.request.url,
                let response = HTTPURLResponse(
                    url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: piece.headers)
            else { return fail(piece.request) }
            task.didReceive(response)
            request.answered = true
        } else if piece.status != nil || piece.from != request.received {
            return fail(piece.request)
        }
        if !piece.data.isEmpty { task.didReceive(piece.data) }
        request.received += piece.data.count
        if request.received >= piece.size {
            requests[piece.request] = nil
            task.didFinish()
        } else if piece.data.isEmpty {
            fail(piece.request)
        } else {
            requests[piece.request] = request
            phone?.fetchMore(page.live, request: piece.request, from: request.received)
        }
    }

    /// The status of an answer to a page or a request the computer no longer runs.
    private static let gone = 410

    private func fail(_ number: Int) {
        requests.removeValue(forKey: number)?.task.didFailWithError(URLError(.resourceUnavailable))
    }

    /// Something the page read changed on the computer: a file, so it loads again, or a
    /// database it asked, so it is told as the computer tells its own pages.
    func changed(reload: Bool) {
        if reload {
            loadAgain()
        } else {
            webView.evaluateJavaScript(page.told)
        }
    }

    // MARK: Navigation

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async
        -> WKNavigationActionPolicy
    {
        let scheme = action.request.url?.scheme?.lowercased() ?? ""
        return !action.shouldPerformDownload && page.schemes.contains(scheme) ? .allow : .cancel
    }

    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse) async
        -> WKNavigationResponsePolicy
    {
        // What the web view can't show it would download, and nothing is downloaded.
        response.canShowMIMEType ? .allow : .cancel
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        // A live page comes back as a browser's tab does.
        loadAgain()
    }

    /// What the page posted: its script errors and what would not load, which the computer's
    /// web views log. No one reads a log here, so they go to the console.
    fileprivate func said(_ message: Any) {
        print("live page \(page.live): \(message)")
    }
}

/// Takes WebKit's calls for a live page's web view, which WebKit holds strongly, and passes them
/// on to it without keeping it alive.
private final class Forwarder: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
    weak var web: LiveWeb?

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        MainActor.assumeIsolated {
            guard let web else { return task.didFailWithError(URLError(.cancelled)) }
            web.start(task)
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {
        MainActor.assumeIsolated { web?.stop(task) }
    }

    func userContentController(
        _ controller: WKUserContentController, didReceive message: WKScriptMessage
    ) {
        MainActor.assumeIsolated { web?.said(message.body) }
    }
}

#if canImport(UIKit)
    private struct LiveWebView: UIViewRepresentable {
        let page: LivePage
        let phone: Phone

        func makeCoordinator() -> LiveWeb { LiveWeb(page: page, phone: phone) }
        func makeUIView(context: Context) -> WKWebView { context.coordinator.webView }
        func updateUIView(_ view: WKWebView, context: Context) {}
        static func dismantleUIView(_ view: WKWebView, coordinator: LiveWeb) { coordinator.close() }
    }
#else
    private struct LiveWebView: NSViewRepresentable {
        let page: LivePage
        let phone: Phone

        func makeCoordinator() -> LiveWeb { LiveWeb(page: page, phone: phone) }
        func makeNSView(context: Context) -> WKWebView { context.coordinator.webView }
        func updateNSView(_ view: WKWebView, context: Context) {}
        static func dismantleNSView(_ view: WKWebView, coordinator: LiveWeb) { coordinator.close() }
    }
#endif
