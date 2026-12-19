import Foundation
import Testing
import WebKit

/// Serves one page at `nr://files/…`, as the computer answers a live page's web view.
@MainActor
private final class OnePage: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
    let page: String
    private(set) var said: String?

    init(page: String) { self.page = page }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let url = task.request.url ?? URL(string: "nr://files/")!
        let headers = ["Content-Type": "text/html; charset=utf-8"]
        task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!)
        task.didReceive(Data((url.lastPathComponent == "index.html" ? page : "<p>other</p>").utf8))
        task.didFinish()
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        said = message.body as? String
    }
}

/// The computer's first script of a live page (`no-peers.js`), run as a phone's web view runs it:
/// at the start of every frame. A phone's web view has no switch for WebRTC, whose peer
/// connections reach the network past the block list, so the script takes its constructors from
/// every window of the page.
@MainActor
struct NoPeersTests {
    /// The script as the computer sends it.
    static let script: String = {
        let file = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("../native/core/assets/host/no-peers.js").standardized
        return (try? String(contentsOf: file, encoding: .utf8)) ?? ""
    }()

    /// What `page` posts as `nr.postMessage(…)` once it has run, in a web view running the script.
    func run(_ page: String) async -> [String: String] {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let served = OnePage(page: page)
        configuration.setURLSchemeHandler(served, forURLScheme: "nr")
        configuration.userContentController.add(served, name: "nr")
        configuration.userContentController.addUserScript(
            WKUserScript(source: NoPeersTests.script, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 600), configuration: configuration)
        view.load(URLRequest(url: URL(string: "nr://files/index.html")!))
        // Waited for by letting go of the main thread: WebKit answers on it.
        let until = Date().addingTimeInterval(20)
        while served.said == nil, Date() < until {
            try? await Task.sleep(for: .milliseconds(50))
        }
        let said = Data((served.said ?? "{}").utf8)
        return (try? JSONSerialization.jsonObject(with: said) as? [String: String]) ?? [:]
    }

    /// A frame made with an address to load is on a first, empty window until its document
    /// comes, and WebKit runs nothing there: before, the page found WebRTC in that window by
    /// each of these ways, and a peer connection made from it worked.
    @Test func noWindowOfThePageHasWebRTCWhereverThePageReachesIt() async throws {
        try #require(!NoPeersTests.script.isEmpty, "the computer's script is beside this repository's phone app")
        let page = """
            <!doctype html><body>
            <iframe id="parsed" src="nr://files/other.html"></iframe>
            <script>
            var out = {};
            function kind(win) { try { return typeof win.RTCPeerConnection; } catch (e) { return "refused"; } }
            function last() { var n = 0; while (window[n]) n += 1; return window[n - 1]; }
            function framed() { var f = document.createElement("iframe"); f.src = "nr://files/other.html"; return f; }
            out.parsedByNumber = kind(window[0]);
            out.parsed = kind(document.getElementById("parsed").contentWindow);
            var made = document.createElement("iframe"); made.srcdoc = "<p>x</p>"; made.name = "named";
            document.body.appendChild(made);
            out.made = kind(made.contentWindow);
            out.byName = kind(window.named);
            document.body.appendChild(framed()); out.appendedByNumber = kind(last());
            document.body.insertAdjacentHTML("beforeend", "<iframe src='nr://files/other.html'></iframe>");
            out.fromMarkup = kind(last());
            var holder = document.createElement("div"); document.body.appendChild(holder);
            holder.innerHTML = "<iframe srcdoc='y'></iframe>"; out.innerHTML = kind(last());
            var shadow = holder.attachShadow({ mode: "open" }); var hidden = framed(); shadow.appendChild(hidden);
            out.inShadow = kind(hidden.contentDocument.defaultView);
            document.write("<iframe id='written' src='nr://files/other.html'></iframe>");
            out.written = kind(document.getElementById("written").contentWindow);
            out.top = kind(window);
            window.webkit.messageHandlers.nr.postMessage(JSON.stringify(out));
            </script>
            """
        let said = await run(page)
        #expect(said.count == 10, "\(said)")
        for (way, kind) in said {
            #expect(kind == "undefined", "\(way) reaches WebRTC")
        }
    }

    /// The script takes only WebRTC: a frame still loads, and its own scripts run.
    @Test func framesStillLoadAndRunTheirScripts() async throws {
        try #require(!NoPeersTests.script.isEmpty)
        let page = """
            <!doctype html><body><script>
            var frame = document.createElement("iframe");
            frame.srcdoc = "<p id=p>hi</p><script>parent.ran = typeof document.body;<\\/script>";
            frame.onload = function () {
              window.webkit.messageHandlers.nr.postMessage(JSON.stringify({
                text: frame.contentDocument.getElementById("p").textContent, ran: window.ran }));
            };
            document.body.appendChild(frame);
            </script>
            """
        #expect(await run(page) == ["text": "hi", "ran": "object"])
    }
}
