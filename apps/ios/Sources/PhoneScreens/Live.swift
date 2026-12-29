import PhoneLink
import SwiftUI
import WebKit

/// What takes a live page's answers and changes: its web view.
@MainActor
protocol LiveAnswering: AnyObject {
    func take(_ piece: Fetched)
    func changed(reload: Bool)
    /// Request `request` could not be passed to the computer.
    func unsent(_ request: Int, why: Phone.Unsent)
    /// The link ended, and no answer comes for the requests on their way.
    func linkEnded()
}

/// A live page's web view, held without keeping it alive.
struct LiveViewHold {
    weak var view: LiveAnswering?
}

/// An HTML file of the computer's drive running as a live page (docs/phone-link.md, Live pages).
struct LivePageView: View {
    let page: LivePage
    /// Set for a page shown as a widget of Home.
    var asWidget: Pinned?
    /// Opens what the page asks to open when it is pressed (`window.__nr.open`).
    let open: (String) -> Void
    @Environment(Phone.self) private var phone

    /// What is a widget's alone: the theme it takes, and who hears how tall all it holds is,
    /// whenever that changes.
    struct Pinned {
        var skin: WidgetSkin?
        /// Counts the times the page came into sight with nothing scrolled.
        var looks = 0
        let tall: (CGFloat) -> Void
    }

    var body: some View {
        // A page the computer runs anew, after the link came back, stays in the web view it has.
        LiveWebView(page: page, asWidget: asWidget, open: open, phone: phone).id(page.setting)
    }
}

extension LivePage {
    /// All a web view is made from: the page without its name, which is new on each link.
    var setting: LivePage {
        var page = self
        page.live = ""
        return page
    }
}

/// The theme as a widget's page takes it (docs/widgets.md): every colour as `--nr-<name>` on its
/// root, and what it stands on where the person chose that.
struct WidgetSkin: Equatable {
    var colors: [String: String]
    /// The CSS its own ground gives way to; `nil` where the page keeps its own.
    var ground: String?

    init?(_ skin: Skin, on background: String?) {
        guard let dress = skin.dress else { return nil }
        colors = dress.colors
        let plain = { (name: String) in dress.colors[name].map { String($0.prefix(7)) } }
        switch background {
        case nil, "theme": ground = nil
        // The card's glass is under the page, or the painting itself.
        case "glass" where dress.picture != nil, "none": ground = "transparent"
        case "glass", "solid":
            ground = plain("panel")
            // What the page paints with it keeps the panel's colour.
            for name in ["panel", "background"] { colors[name] = plain(name) }
        case let own?: ground = own
        }
    }

    /// Puts it on the page's root, in place of what was put on before. A sheet of the app's has the
    /// ground, so what the page says of itself is not lost.
    var script: String {
        """
        ((colors, ground) => {
          for (const name in colors) document.documentElement.style.setProperty("--nr-" + name, colors[name]);
          const others = document.adoptedStyleSheets.filter((sheet) => sheet !== window.__nrGround);
          if (ground === null) { document.adoptedStyleSheets = others; return }
          const sheet = window.__nrGround = new CSSStyleSheet();
          sheet.insertRule(":root {}");
          sheet.insertRule("body { background: none !important }", 1);
          sheet.cssRules[0].style.setProperty("background", ground, "important");
          document.adoptedStyleSheets = [...others, sheet];
        })(\(WidgetSkin.json(colors)), \(WidgetSkin.json(ground)))
        """
    }

    private static func json(_ value: some Encodable) -> String {
        (try? JSONEncoder().encode(value)).flatMap { String(data: $0, encoding: .utf8) } ?? "null"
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

    /// The name `pressScript` posts to. Both are in a world of the app's own, where the page's
    /// scripts reach neither.
    static let presses = "pressed"
    /// Says that the person clicked: a click that a script made is not trusted.
    static let pressScript = """
        addEventListener("click", (event) => {
          if (event.isTrusted) webkit.messageHandlers.pressed.postMessage(null);
        }, true);
        """

    /// Marks the page's root as the computer marks one that is pinned (docs/widgets.md), and says
    /// how tall all the page holds is, whenever that changes. The page's own height would not do:
    /// one at least as tall as its view would never say that it holds less.
    ///
    /// One that grew by just the room it was given, as `100vh` with a margin does, would do so
    /// without end: it stays as it is, and its last bit is scrolled to `inside`.
    static let widgetScript = """
        document.documentElement.setAttribute("data-nr-widget", "");
        addEventListener("DOMContentLoaded", function () {
          var body = document.body, said = 0, room = innerHeight, sizes = new ResizeObserver(say);
          function say() {
            var all = document.createRange(), style = getComputedStyle(body);
            all.selectNodeContents(body);
            var foot = all.getBoundingClientRect().bottom + scrollY;
            var tall = Math.ceil(foot + parseFloat(style.paddingBottom) + parseFloat(style.marginBottom));
            var given = innerHeight - room, grew = tall - said;
            room = innerHeight;
            if (!grew) return;
            said = tall;
            var chases = given > 0 && tall > room && Math.abs(grew - given) <= 1;
            window.__nrPost(chases ? { type: "tall", height: room, inside: true } : { type: "tall", height: tall });
          }
          function watch() {
            sizes.disconnect();
            for (var child of body.children) sizes.observe(child);
            say();
          }
          new MutationObserver(watch).observe(body, { childList: true });
          addEventListener("resize", say);
          watch();
        });
        """
    /// The tallest a widget grows to show all its page holds, some seven screens: a finger on it
    /// then moves Home and nothing else. At three pixels a point more would not fit the 16,384 an
    /// iPhone draws in one piece. A taller page scrolls inside.
    nonisolated static let widgetMost: CGFloat = 5000
    /// How long after a press a page may open a file for it, as on the computer.
    static let actsWithin: Duration = .seconds(5)
    /// How long after a finger's press its click may come.
    static let clicksWithin: Duration = .seconds(1)

    private(set) var page: LivePage
    let webView: WKWebView
    /// Opens what the page asks to open.
    var open: (String) -> Void
    /// Hears how tall what a widget holds is.
    private let asWidget: ((CGFloat) -> Void)?
    /// The theme a widget takes.
    var skin: WidgetSkin? {
        didSet { if skin != oldValue { dress() } }
    }
    /// WebKit paints as much of a page as is in sight, and looks for that only as something scrolls.
    var looks = 0 {
        didSet {
            #if os(iOS)
                guard looks != oldValue else { return }
                let at = webView.scrollView.contentOffset
                webView.scrollView.contentOffset.y = at.y + 1
                webView.scrollView.contentOffset = at
            #endif
        }
    }
    /// When the person last pressed in the page, and whether it opened something for that. The
    /// page can't say so itself: its scripts can post what they like.
    private var pressed: (at: ContinuousClock.Instant, opened: Bool)?
    private weak var phone: Phone?
    /// Takes WebKit's calls for this, which WebKit holds on to, without keeping this alive.
    private let forwarder: Forwarder
    #if os(iOS)
        /// Hands Home the finger where nothing in a widget moves for it.
        private var handOver: HandOver?
    #endif
    /// The requests on their way to the computer.
    private var requests = LiveRequests()
    /// Whether the block list is in place, before which nothing loads.
    private var guarded = false

    init(
        page: LivePage, asWidget: LivePageView.Pinned? = nil, phone: Phone,
        open: @escaping (String) -> Void
    ) {
        self.page = page
        self.asWidget = asWidget?.tall
        skin = asWidget?.skin
        self.phone = phone
        self.open = open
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
        // The page's scripts may post as they begin.
        for script in [LiveWeb.bridgeScript] + page.scripts {
            controller.addUserScript(
                WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        }
        if asWidget != nil {
            controller.addUserScript(
                WKUserScript(
                    source: LiveWeb.widgetScript, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        if let skin = asWidget?.skin {
            controller.addUserScript(
                WKUserScript(source: skin.script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        controller.addUserScript(
            WKUserScript(
                source: LiveWeb.pressScript, injectionTime: .atDocumentStart, forMainFrameOnly: false,
                in: .defaultClient))
        controller.add(forwarder, name: LiveWeb.bridge)
        controller.add(forwarder, contentWorld: .defaultClient, name: LiveWeb.presses)
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init()
        forwarder.web = self
        webView.navigationDelegate = self
        #if os(iOS)
            // What is behind the page shows until it is drawn, not a white sheet.
            webView.isOpaque = false
            // A hold on a widget moves it (`Holds`), and its links lead to nothing to look into.
            webView.allowsLinkPreview = asWidget == nil
            let presses = UITapGestureRecognizer(target: self, action: #selector(press))
            presses.cancelsTouchesInView = false
            presses.delegate = self
            webView.addGestureRecognizer(presses)
            if asWidget != nil { handOver = HandOver(of: webView) }
        #endif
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

    /// The computer runs the page anew as `page`, after the link came back. It loads again where it
    /// is, since any file or database it read may have changed meanwhile, and what it showed stays
    /// until it is drawn again.
    func run(_ page: LivePage) {
        guard page.live != self.page.live else { return }
        requests.failAll(.networkConnectionLost)
        self.page = page
        phone?.answer(page.live, to: self)
        loadAgain()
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
        requests.forgetAll()
        webView.stopLoading()
        webView.configuration.userContentController.removeAllScriptMessageHandlers()
    }

    // MARK: Requests

    /// Passes a request of the web view to the computer.
    fileprivate func start(_ task: any WKURLSchemeTask) {
        let number = requests.start(task)
        phone?.fetch(
            page.live, request: number, url: task.request.url?.absoluteString ?? "",
            range: task.request.value(forHTTPHeaderField: "Range"))
    }

    /// The web view no longer wants `task`: what comes for it is dropped, as WebKit takes
    /// nothing more for a task it stopped.
    fileprivate func stop(_ task: any WKURLSchemeTask) {
        requests.stop(task)
    }

    /// A piece of an answer came. The next piece is asked for, or the answer is whole.
    func take(_ piece: Fetched) {
        if case .more(let from) = requests.take(piece) {
            phone?.fetchMore(page.live, request: piece.request, from: from)
        }
    }

    func unsent(_ request: Int, why: Phone.Unsent) {
        requests.unsent(request, why: why)
    }

    func linkEnded() {
        requests.failAll(.networkConnectionLost)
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

    /// Puts the theme on the page as it is. Without one it keeps the last, as when the link ends.
    private func dress() {
        guard let skin else { return }
        webView.evaluateJavaScript(skin.script + "; null")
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

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        // The theme may have changed since the web view was made, whose script has the first.
        dress()
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        #if os(iOS)
            // A page with no ground of its own stands on the web's, as on the computer, and a widget
            // on its card's.
            webView.isOpaque = skin == nil
        #endif
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        // A live page comes back as a browser's tab does.
        loadAgain()
    }

    /// The person pressed in the page.
    @objc func press() {
        pressed = (at: .now, opened: false)
    }

    /// The person clicked in the page (`pressScript`), as VoiceOver, Switch Control and a keyboard
    /// do with no finger on it. A finger's click is of the press noted already.
    fileprivate func clicked() {
        if let pressed, pressed.at.duration(to: .now) < LiveWeb.clicksWithin { return }
        press()
    }

    /// Whether the person pressed in the page just now, for which it may open one thing.
    private func acted() -> Bool {
        guard let press = pressed, !press.opened, press.at.duration(to: .now) < LiveWeb.actsWithin
        else { return false }
        pressed?.opened = true
        return true
    }

    /// What a page posts that this does something with.
    private struct Said: Decodable {
        var type: String
        /// What it asks to `open`, as the page named it (`page-open.js`).
        var path: String?
        /// How `tall` what a widget holds is.
        var height: CGFloat?
        /// It holds a little more than that, however tall it is made.
        var inside: Bool?
    }

    /// What the page posted. Its script errors and what would not load, which the computer's web
    /// views log, no one reads here, so they go to the console.
    func said(_ message: Any) {
        let said = (message as? String).flatMap {
            try? JSONDecoder().decode(Said.self, from: Data($0.utf8))
        }
        switch (said?.type, said?.path, said?.height) {
        case ("open", let asked?, _):
            guard acted() else { return }
            open(asked)
        case ("tall", _, let height?) where asWidget != nil:
            #if os(iOS)
                // One that is all in sight leaves the finger to Home.
                webView.scrollView.isScrollEnabled = said?.inside == true || height > LiveWeb.widgetMost
            #endif
            asWidget?(height)
        default: print("live page \(page.live): \(message)")
        }
    }
}

#if os(iOS)
    extension LiveWeb: UIGestureRecognizerDelegate {
        /// The page takes its presses as ever: this only notes that there was one.
        func gestureRecognizer(
            _ recognizer: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { true }
    }

    /// Hands the scroll view a page stands in a finger that nothing in the page moves any further
    /// for, as at the end of a list that scrolls there. UIKit hands it to the next scroll view out
    /// alone, which is the page's own: at its end too, that one kept it, and Home stood still.
    @MainActor
    private final class HandOver: NSObject, UIGestureRecognizerDelegate {
        private weak var page: UIView?
        /// What scrolls in the page under the finger.
        private var under: [UIScrollView] = []

        init(of page: UIView) {
            self.page = page
            super.init()
            // It does nothing itself: that it begins is what stops the page's own.
            let drag = UIPanGestureRecognizer()
            drag.cancelsTouchesInView = false
            drag.delegate = self
            page.addGestureRecognizer(drag)
        }

        func gestureRecognizer(_ drag: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            under = []
            var view = touch.view
            while let part = view, part !== page {
                if let part = part as? UIScrollView { under.append(part) }
                view = part.superview
            }
            return true
        }

        func gestureRecognizerShouldBegin(_ drag: UIGestureRecognizer) -> Bool {
            guard let way = (drag as? UIPanGestureRecognizer)?.velocity(in: page), abs(way.y) > abs(way.x)
            else { return false }
            return !under.contains { part in
                guard part.isScrollEnabled else { return false }
                let inset = part.adjustedContentInset, at = part.contentOffset.y
                let end = part.contentSize.height + inset.bottom - part.bounds.height
                return way.y < 0 ? at < end - 1 : at > 1 - inset.top
            }
        }

        /// The page's own wait to hear that something in it moves.
        func gestureRecognizer(
            _ drag: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool { scrolls(other, inPage: true) }

        func gestureRecognizer(
            _ drag: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { scrolls(other, inPage: false) }

        private func scrolls(_ other: UIGestureRecognizer, inPage: Bool) -> Bool {
            guard let page, let part = other.view as? UIScrollView else { return false }
            return other === part.panGestureRecognizer && part.isDescendant(of: page) == inPage
        }
    }
#endif

/// The requests of a live page's web view on their way to the computer, by the number each was
/// passed with, and how much of each answer came. Each is answered once: finished, or failed
/// when its answer can't be read, it could not be sent, or the link ended before it came.
@MainActor
struct LiveRequests {
    private var waiting: [Int: Waiting] = [:]
    private var numbered = 0

    private struct Waiting {
        let task: any WKURLSchemeTask
        /// Whether the answer's status and headers came.
        var answered = false
        /// How much of the body came.
        var received = 0
    }

    /// What is asked for after a piece of an answer.
    enum Next: Equatable {
        /// The rest of the body, from byte `from`.
        case more(from: Int)
        /// Nothing: the answer is whole, failed, or for a request no longer waited for.
        case nothing
    }

    /// The status of an answer to a page or a request the computer no longer runs.
    static let gone = 410

    /// How many requests wait for their answers.
    var count: Int { waiting.count }

    /// Keeps `task`, returning the number it is passed to the computer with.
    mutating func start(_ task: any WKURLSchemeTask) -> Int {
        numbered += 1
        waiting[numbered] = Waiting(task: task)
        return numbered
    }

    /// Forgets `task`, which WebKit stopped and which takes nothing more.
    mutating func stop(_ task: any WKURLSchemeTask) {
        let stopped = ObjectIdentifier(task as AnyObject)
        waiting = waiting.filter { ObjectIdentifier($0.value.task as AnyObject) != stopped }
    }

    /// Forgets every request, with the web view that made them.
    mutating func forgetAll() {
        waiting.removeAll()
    }

    /// Hands a piece of an answer to its request: its status and headers when it is the first,
    /// then bytes of its body.
    mutating func take(_ piece: Fetched) -> Next {
        guard var request = waiting[piece.request] else { return .nothing }
        let task = request.task
        if !request.answered {
            guard let status = piece.status, status != LiveRequests.gone, let url = task.request.url,
                let response = HTTPURLResponse(
                    url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: piece.headers)
            else { return failed(piece.request) }
            task.didReceive(response)
            request.answered = true
        } else if piece.status != nil || piece.from != request.received {
            return failed(piece.request)
        }
        if !piece.data.isEmpty { task.didReceive(piece.data) }
        request.received += piece.data.count
        if request.received >= piece.size {
            waiting[piece.request] = nil
            task.didFinish()
            return .nothing
        }
        if piece.data.isEmpty { return failed(piece.request) }
        waiting[piece.request] = request
        return .more(from: request.received)
    }

    /// Fails request `number` with `why`.
    mutating func fail(_ number: Int, _ why: URLError.Code) {
        waiting.removeValue(forKey: number)?.task.didFailWithError(URLError(why))
    }

    /// Fails request `number`, which could not be passed to the computer for `why`.
    mutating func unsent(_ number: Int, why: Phone.Unsent) {
        switch why {
        case .tooLong: fail(number, .dataLengthExceedsMaximum)
        case .noLink: fail(number, .networkConnectionLost)
        }
    }

    /// Fails every request on its way with `why`: none of them will be answered.
    mutating func failAll(_ why: URLError.Code) {
        for number in waiting.keys.sorted() { fail(number, why) }
    }

    private mutating func failed(_ number: Int) -> Next {
        fail(number, .resourceUnavailable)
        return .nothing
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
        MainActor.assumeIsolated {
            if message.name == LiveWeb.presses { web?.clicked() } else { web?.said(message.body) }
        }
    }
}

#if canImport(UIKit)
    private struct LiveWebView: UIViewRepresentable {
        let page: LivePage
        let asWidget: LivePageView.Pinned?
        let open: (String) -> Void
        let phone: Phone

        func makeCoordinator() -> LiveWeb {
            LiveWeb(page: page, asWidget: asWidget, phone: phone, open: open)
        }
        func makeUIView(context: Context) -> WKWebView { context.coordinator.webView }
        func updateUIView(_ view: WKWebView, context: Context) {
            context.coordinator.open = open
            context.coordinator.skin = asWidget?.skin
            context.coordinator.run(page)
            context.coordinator.looks = asWidget?.looks ?? 0
        }
        static func dismantleUIView(_ view: WKWebView, coordinator: LiveWeb) { coordinator.close() }
    }
#else
    private struct LiveWebView: NSViewRepresentable {
        let page: LivePage
        let asWidget: LivePageView.Pinned?
        let open: (String) -> Void
        let phone: Phone

        func makeCoordinator() -> LiveWeb {
            LiveWeb(page: page, asWidget: asWidget, phone: phone, open: open)
        }
        func makeNSView(context: Context) -> WKWebView { context.coordinator.webView }
        func updateNSView(_ view: WKWebView, context: Context) {
            context.coordinator.open = open
            context.coordinator.skin = asWidget?.skin
            context.coordinator.run(page)
        }
        static func dismantleNSView(_ view: WKWebView, coordinator: LiveWeb) { coordinator.close() }
    }
#endif
