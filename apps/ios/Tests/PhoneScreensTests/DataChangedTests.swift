import Foundation
import Testing
import WebKit

/// Serves pages at `nr://files/…` by their names, as the computer answers a live page's web view,
/// and keeps what the top page posts.
@MainActor
private final class Pages: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
    let pages: [String: String]
    private(set) var said: String?

    init(_ pages: [String: String]) { self.pages = pages }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let url = task.request.url ?? URL(string: "nr://files/")!
        let headers = ["Content-Type": "text/html; charset=utf-8"]
        task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!)
        task.didReceive(Data((pages[url.lastPathComponent] ?? "").utf8))
        task.didFinish()
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        said = message.body as? String
    }
}

/// What the computer has a live page's web view run when a database the page asked changed
/// (`data-changed.js`, the `told` of docs/phone-link.md), run as a phone's web view and the
/// computer's own run it: in the top window, with the computer's first script in every frame.
@MainActor
struct DataChangedTests {
    /// A script of the computer's page host, as the computer sends it.
    static func script(_ name: String) -> String {
        let file = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("../native/core/assets/host/\(name)").standardized
        return (try? String(contentsOf: file, encoding: .utf8)) ?? ""
    }

    /// A page that frames a tab, which frames another page, as `Apps.html` frames the pages it
    /// shows as tabs, with a frame of its own words and one of another origin before them. Each
    /// window of the page's origin notes, in the top's `heard`, each time it hears the change.
    static let pages: [String: String] = {
        let hears = { (name: String) in
            "<script>addEventListener('nr:change', function (e) { top.heard.push('\(name)' + (e instanceof Event ? '' : ' (not its own event)')); });</script>"
        }
        return [
            "index.html": """
            <!doctype html><script>window.heard = [];</script>\(hears("top"))
            <iframe src="data:text/html,<iframe srcdoc='x'></iframe>"></iframe>
            <iframe srcdoc="\(hears("words").replacingOccurrences(of: "'", with: "&apos;"))"></iframe>
            <iframe src="nr://files/tab.html"></iframe>
            <script>
            addEventListener("load", function () { window.webkit.messageHandlers.nr.postMessage("loaded"); });
            </script>
            """,
            // A page's own `length` hides nothing of its frames.
            "tab.html":
                "<!doctype html><script>var length = 0;</script>\(hears("tab"))<iframe src='nr://files/inner.html'></iframe>",
            "inner.html": "<!doctype html>\(hears("inner"))<p>rows</p>",
        ]
    }()

    /// Before, the change was dispatched on the top window alone, so a page in a frame (a tab of
    /// a page that frames its others) never heard it and never asked its database again.
    @Test func everyWindowOfThePageHearsADatabaseChangedOnce() async throws {
        let told = DataChangedTests.script("data-changed.js")
        let noPeers = DataChangedTests.script("no-peers.js")
        try #require(!told.isEmpty && !noPeers.isEmpty, "the computer's scripts are beside this repository's phone app")
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let served = Pages(DataChangedTests.pages)
        configuration.setURLSchemeHandler(served, forURLScheme: "nr")
        configuration.userContentController.add(served, name: "nr")
        configuration.userContentController.addUserScript(
            WKUserScript(source: noPeers, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 600), configuration: configuration)
        view.load(URLRequest(url: URL(string: "nr://files/index.html")!))
        // Waited for by letting go of the main thread: WebKit answers on it.
        let until = Date().addingTimeInterval(20)
        while served.said == nil, Date() < until {
            try? await Task.sleep(for: .milliseconds(50))
        }
        try #require(served.said == "loaded", "the page and its frames loaded")

        _ = try? await view.evaluateJavaScript(told)
        let heard = try await view.evaluateJavaScript("JSON.stringify(window.heard.slice().sort())") as? String
        #expect(heard == #"["inner","tab","top","words"]"#)
    }
}

/// What the computer's first script (`page-errors.js`) tells the app of a page's errors, in WebKit,
/// which draws pages on a Mac, on Linux and on a phone.
@MainActor
struct PageErrorsTests {
    /// Before, an error made in a script of the computer's, as a database's refusal is
    /// (`page-data.js`), came as "Script error." and nothing else, so an agent asked to put the
    /// page right was not told what was wrong.
    @Test func anErrorAPageHandsOnKeepsItsWords() async throws {
        let errors = DataChangedTests.script("page-errors.js")
        try #require(!errors.isEmpty, "the computer's scripts are beside this repository's phone app")
        let bridge =
            "window.__nrPost = function (message) { window.webkit.messageHandlers.nr.postMessage(JSON.stringify(message)); };"
        let refuses = "window.refusal = function () { return new Error('no such table: tasks'); };"
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let served = Pages(["index.html": "<!doctype html><script>reportError(window.refusal());</script>"])
        configuration.setURLSchemeHandler(served, forURLScheme: "nr")
        configuration.userContentController.add(served, name: "nr")
        for script in [bridge, errors, refuses] {
            configuration.userContentController.addUserScript(
                WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        }
        let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 600), configuration: configuration)
        view.load(URLRequest(url: URL(string: "nr://files/index.html")!))
        // The first thing posted is that the page begins.
        let until = Date().addingTimeInterval(20)
        while served.said?.contains(#""type":"error""#) != true, Date() < until {
            try? await Task.sleep(for: .milliseconds(50))
        }
        #expect(served.said?.contains("no such table: tasks") == true, "\(served.said ?? "nothing was said")")
    }
}
