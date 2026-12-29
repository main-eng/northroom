import Foundation
import PhoneLink
import Testing
import WebKit

@testable import PhoneScreens

/// The computer's Home on the phone: which pages run, in what order they stand, and what a press
/// in one opens.
@MainActor
struct HomeTests {
    private func page(_ path: String, height: Int = 8, page: Int = 0, x: Int = 0, y: Int = 0) -> PinnedPage {
        PinnedPage(path: path, cells: .init(page: page, x: x, y: y, width: 12, height: height))
    }

    private func live(scripts: String = "[]") throws -> LivePage {
        let told =
            #"{"type":"live","file":"f","live":"l1","entry":"nr://files/A.html","scripts":\#(scripts),"rules":{"name":"none","list":"[]"},"schemes":["nr","about"],"web":{"video":false,"sound":false,"windows":false,"fullscreen":false,"airplay":false},"told":""}"#
        guard case .live(_, let page)? = Tell(Data(told.utf8)) else { throw CocoaError(.coderReadCorrupt) }
        return page
    }

    /// Shows `html` in `web`, in place of the page no computer sends.
    private func show(_ html: String, in web: LiveWeb) async throws {
        for _ in 0..<100 {
            if try await web.webView.evaluateJavaScript("window.shown === true") as? Bool == true { return }
            if !web.webView.isLoading {
                web.webView.loadHTMLString("<!doctype html>\(html)<script>shown = true</script>", baseURL: nil)
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        Issue.record("the page did not load")
    }

    @Test func shortWidgetsComeFirstAndEqualOnesAsTheyAreRead() {
        let pages = [
            page("/d/Tall.html", height: 32), page("/d/Second page.html", page: 1),
            page("/d/Right.html", x: 20), page("/d/Left.html"), page("/d/Below.html", y: 9),
        ]
        let names = HomeScreen.inOrder(pages).map(\.name)
        #expect(names == ["Left", "Right", "Below", "Second page", "Tall"])
    }

    /// One pinned since stands after those the person put in order.
    @Test func widgetsStandAsThePersonPutThem() {
        let pages = [page("/d/Tall.html", height: 32), page("/d/New.html"), page("/d/Short.html", height: 6)]
        let said = ["/d/Tall.html", "/d/Gone.html", "/d/Short.html"]
        #expect(HomeScreen.inOrder(pages, said: said).map(\.name) == ["Tall", "Short", "New"])
        #expect(HomeScreen.inOrder(pages, said: ["/d/Short.html"]).map(\.name) == ["Short", "New", "Tall"])
    }

    @Test func aWidgetIsAboutAsTallAsOnTheComputerOrAsWhatItHolds() {
        #expect(page("/d/A.html", height: 9).height(holding: nil) == 180)
        #expect(page("/d/A.html", height: 5).height(holding: 40) == 120)
        #expect(page("/d/A.html", height: 32).height(holding: 400) == 460)
        #expect(page("/d/A.html", height: 23).height(holding: 512) == 512)
        #expect(page("/d/A.html", height: 32).height(holding: 1240) == 1240)
        #expect(page("/d/A.html", height: 23).height(holding: 40000) == LiveWeb.widgetMost)
    }

    /// A page at least as tall as its view says how tall what it holds is, when that grows and
    /// when it shrinks again.
    @Test func aWidgetSaysHowTallWhatItHoldsIs() async throws {
        final class Hears: NSObject, WKScriptMessageHandler {
            var said: [String] = []
            func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
                said.append(message.body as? String ?? "")
            }
        }
        let hears = Hears()
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.add(hears, name: LiveWeb.bridge)
        for script in [LiveWeb.bridgeScript, LiveWeb.widgetScript] {
            configuration.userContentController.addUserScript(
                WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        }
        let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 300, height: 200), configuration: configuration)
        view.loadHTMLString(
            """
            <!doctype html><style>body { margin: 0; padding: 10px; min-height: 100vh; box-sizing: border-box }</style>
            <div id="a" style="height: 100px"></div>
            """, baseURL: nil)
        func waitFor(_ height: Int) async throws -> Bool {
            for _ in 0..<100 {
                if hears.said.last == #"{"type":"tall","height":\#(height)}"# { return true }
                try await Task.sleep(for: .milliseconds(50))
            }
            return false
        }
        #expect(try await waitFor(120))
        _ = try await view.evaluateJavaScript("document.querySelector('#a').style.height = '500px'")
        #expect(try await waitFor(520))
        _ = try await view.evaluateJavaScript(
            "document.querySelector('#a').style.height = '60px'; document.body.append(document.createElement('hr')); document.querySelector('hr').style = 'margin: 0; border: 0; height: 20px'")
        #expect(try await waitFor(100))
        #expect(try await view.evaluateJavaScript("document.documentElement.hasAttribute('data-nr-widget')") as? Bool == true)
    }

    /// Its card is made as tall as it says. A page a little taller than any room it is given would grow
    /// without end; one whose rows come later grows for them.
    @Test func aWidgetTallerThanItsRoomHoweverTallStaysAsItIs() async throws {
        final class Card: NSObject, WKScriptMessageHandler {
            struct Said: Decodable, Equatable {
                var height: CGFloat
                var inside: Bool?
            }
            weak var view: WKWebView?
            var said: [Said] = []
            func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
                guard let text = message.body as? String,
                    let said = try? JSONDecoder().decode(Said.self, from: Data(text.utf8))
                else { return }
                self.said.append(said)
                view?.frame.size.height = max(200, min(said.height, LiveWeb.widgetMost))
            }
        }
        func shows(_ page: String) async throws -> (Card, WKWebView) {
            let card = Card(), configuration = WKWebViewConfiguration()
            configuration.userContentController.add(card, name: LiveWeb.bridge)
            for script in [LiveWeb.bridgeScript, LiveWeb.widgetScript] {
                configuration.userContentController.addUserScript(
                    WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
            }
            let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 300, height: 200), configuration: configuration)
            card.view = view
            view.loadHTMLString("<!doctype html><style>body { margin: 0 }</style>" + page, baseURL: nil)
            try await rests(card)
            return (card, view)
        }
        /// Waits until it has said nothing new for half a second.
        func rests(_ card: Card) async throws {
            var before = -1
            for _ in 0..<40 where before != card.said.count || before == 0 {
                before = card.said.count
                try await Task.sleep(for: .milliseconds(500))
            }
        }
        let rows = "document.body.insertAdjacentHTML('beforeend', '<p style=\"margin: 0; height: 700px\"></p>'); null"

        let (filling, full) = try await shows("<main style='height: 100vh; margin: 16px; overflow: hidden'></main>")
        #expect(filling.said == [.init(height: 216), .init(height: 216, inside: true)])
        _ = try await full.evaluateJavaScript(rows)
        try await rests(filling)
        #expect(filling.said.last?.inside == true && filling.said.count < 6, "\(filling.said)")

        let (plain, view) = try await shows("<p style='margin: 0; height: 1240px'></p>")
        #expect(plain.said == [.init(height: 1240)])
        _ = try await view.evaluateJavaScript(rows)
        try await rests(plain)
        #expect(plain.said == [.init(height: 1240), .init(height: 1940)])
    }

    @Test func aPageNamesAFileFromItsFolderOrFromTheTopOfTheDrive() {
        let pinned = page("/Users/ada/Drive/Schedules/Quick links.html")
        #expect(Phone.path(of: "/Tasks/To do.html", from: pinned) == "Tasks/To do.html")
        #expect(Phone.path(of: "Sites.csv", from: pinned) == "/Users/ada/Drive/Schedules/Sites.csv")
        #expect(Phone.path(of: "../Plans/Board.html", from: pinned) == "/Users/ada/Drive/Plans/Board.html")
        #expect(Phone.path(of: "/../secrets.txt", from: pinned) == nil)
        #expect(Phone.path(of: "/", from: pinned) == nil)
    }

    @Test func onlyAWebsiteOpensOutsideTheApp() {
        #expect(HomeScreen.site("https://robinhood.com/")?.host() == "robinhood.com")
        for other in ["/Tasks/To do.html", "http://example.com/", "tel:5551234", "northroom://pair", "https:", "To do.html"] {
            #expect(HomeScreen.site(other) == nil, "\(other)")
        }
    }

    /// The computer runs eight live pages for a phone and ends its oldest for a ninth, which the
    /// phone would not hear of.
    @Test func aFileThatIsOpenedTakesThePlaceOfTheWidgetSeenLongestAgo() {
        let phone = Phone()
        for number in 1...8 { phone.widget("/d/\(number).html", is: .inSight) }
        phone.widget("/d/1.html", is: .away)
        phone.widget("/d/1.html", is: .inSight)
        #expect(phone.lived.count == 8)
        phone.openLive("a file")
        #expect(phone.lived["/d/2.html"] == nil)
        #expect(phone.lived["/d/1.html"] == .opening && phone.lived["a file"] == .opening)
        #expect(phone.lived.count == 8)
        // It runs again once the file is closed.
        phone.closeLive("a file")
        #expect(phone.lived["/d/2.html"] == .opening && phone.lived.count == 8)
    }

    @Test func aWidgetTakesThePlaceOfNoneAsNearAsItself() {
        let phone = Phone()
        for number in 1...8 { phone.widget("/d/\(number).html", is: .inSight) }
        let ninth = "/d/9.html"
        phone.widget(ninth, is: .near)
        phone.widget(ninth, is: .inSight)
        #expect(phone.lived.count == 8 && phone.lived[ninth] == nil)
        phone.widget("/d/3.html", is: .near)
        #expect(phone.lived[ninth] == .opening && phone.lived["/d/3.html"] == nil)
        // One far off goes before one nearer, and none goes while there is no other to run.
        phone.widget("/d/4.html", is: .near)
        phone.widget("/d/4.html", is: .away)
        #expect(phone.lived["/d/3.html"] == .opening && phone.lived["/d/4.html"] == nil)
        phone.widget("/d/5.html", is: .away)
        #expect(phone.lived["/d/5.html"] == .opening && phone.lived.count == 8)
    }

    @Test func aWidgetWhoseFileIsNotThereRunsOnceItIs() throws {
        let phone = Phone()
        phone.can = ["folders", "live"]
        func holds(_ folder: String, at path: String, _ names: String...) throws {
            let list = names.map { #"{"name":"\#($0)","size":1,"changed":1}"# }.joined(separator: ",")
            let packed = try (Data("[\(list)]".utf8) as NSData).compressed(using: .zlib) as Data
            phone.take(.listing(folder: folder, at: path, part: packed.base64EncodedString(), more: false))
        }
        try holds("", at: "/d")
        let path = "/d/Tasks/To do.html"
        phone.widget(path, is: .inSight)
        phone.take(.noLive(file: path))
        #expect(phone.lived[path] == .refused && phone.foldersWatched == ["/d/Tasks"])
        try holds("/d/Tasks", at: "/d/Tasks", "Other.html")
        #expect(phone.lived[path] == .refused)
        try holds("/d/Tasks", at: "/d/Tasks", "Other.html", "To do.html")
        #expect(phone.lived[path] == .opening)
        phone.take(.noLive(file: path))
        phone.widget(path, is: .away)
        #expect(phone.lived[path] == .refused)
        phone.widget(path, is: .near)
        #expect(phone.lived[path] == .opening)
    }

    @Test func aWidgetTakenOffOnTheComputerStopsHere() {
        let phone = Phone()
        phone.tookHome([page("/d/A.html"), page("/d/B.html")])
        phone.widget("/d/A.html", is: .inSight)
        phone.widget("/d/B.html", is: .inSight)
        phone.tookHome([page("/d/B.html")])
        #expect(phone.home?.map(\.path) == ["/d/B.html"])
        #expect(phone.lived["/d/A.html"] == nil && phone.lived["/d/B.html"] == .opening)
        #expect(phone.widgetsRun == ["/d/B.html"])
    }

    @Test func aPageOpensOneThingForEachPressAndNothingByItself() throws {
        var opened: [String] = []
        let web = LiveWeb(page: try live(), phone: Phone()) { opened.append($0) }
        let asks = #"{"type":"open","path":"/Tasks/To do.html"}"#
        web.said(asks)
        #expect(opened.isEmpty)
        web.press()
        web.said(#"{"type":"error","text":"not this"}"#)
        web.said(asks)
        web.said(asks)
        #expect(opened == ["/Tasks/To do.html"])
    }

    @Test func aPagesScriptsPostAsTheyBegin() async throws {
        var heard: [CGFloat] = []
        let page = try live(scripts: #"["window.__nrPost({ type: 'tall', height: 7 })"]"#)
        let web = LiveWeb(page: page, asWidget: .init { heard.append($0) }, phone: Phone()) { _ in }
        try await show("", in: web)
        #expect(heard.contains(7))
    }

    #if os(macOS)
        /// VoiceOver, Switch Control and a keyboard press a button with no finger on it. The page
        /// can't: not by a click it makes, nor by what the app hears of a real one.
        @Test func aPagePressesNothingItself() async throws {
            var opened: [String] = []
            let web = LiveWeb(page: try live(), phone: Phone()) { opened.append($0) }
            let view = web.webView
            view.frame = CGRect(x: 0, y: 0, width: 300, height: 200)
            _ = NSApplication.shared
            let window = NSWindow(
                contentRect: view.frame, styleMask: .borderless, backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = view
            window.orderFrontRegardless()
            defer { window.close() }
            try await show(
                """
                <body style="margin: 0"><button style="width: 300px; height: 200px">Open</button><script>
                  const button = document.querySelector("button");
                  button.onclick = () => window.__nrPost({ type: "open", path: "https://a.b/" });
                  button.click();
                  button.dispatchEvent(new MouseEvent("click", { bubbles: true }));
                  window.webkit.messageHandlers.pressed?.postMessage(null);
                  setInterval(button.onclick, 20);
                </script>
                """, in: web)
            try await Task.sleep(for: .milliseconds(300))
            #expect(opened.isEmpty)
            for kind in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                let press = try #require(
                    NSEvent.mouseEvent(
                        with: kind, location: CGPoint(x: 100, y: 100), modifierFlags: [],
                        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                        context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
                if kind == .leftMouseDown { view.mouseDown(with: press) } else { view.mouseUp(with: press) }
            }
            for _ in 0..<100 where opened.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
            try await Task.sleep(for: .milliseconds(300))
            #expect(opened == ["https://a.b/"])
        }
    #endif
}
