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

    private var live: LivePage {
        get throws {
            let told =
                #"{"type":"live","file":"f","live":"l1","entry":"nr://files/A.html","scripts":[],"rules":{"name":"none","list":"[]"},"schemes":["nr"],"web":{"video":false,"sound":false,"windows":false,"fullscreen":false,"airplay":false},"told":""}"#
            guard case .live(_, let page)? = Tell(Data(told.utf8)) else { throw CocoaError(.coderReadCorrupt) }
            return page
        }
    }

    @Test func shortWidgetsComeFirstAndEqualOnesAsTheyAreRead() {
        let pages = [
            page("/d/Tall.html", height: 32), page("/d/Second page.html", page: 1),
            page("/d/Right.html", x: 20), page("/d/Left.html"), page("/d/Below.html", y: 9),
        ]
        let names = HomeScreen.inOrder(pages).map(\.name)
        #expect(names == ["Left", "Right", "Below", "Second page", "Tall"])
    }

    @Test func aWidgetIsAboutAsTallAsOnTheComputerOrAsWhatItHolds() {
        #expect(page("/d/A.html", height: 9).height(holding: nil) == 180)
        #expect(page("/d/A.html", height: 5).height(holding: 40) == 120)
        #expect(page("/d/A.html", height: 32).height(holding: 400) == 460)
        #expect(page("/d/A.html", height: 23).height(holding: 512) == 512)
        #expect(page("/d/A.html", height: 23).height(holding: 4000) == LiveWeb.widgetMost)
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
    @Test func aNinthLivePageTakesThePlaceOfTheWidgetSeenLongestAgo() {
        let phone = Phone()
        for number in 1...8 { phone.showWidget("/d/\(number).html") }
        phone.showWidget("/d/1.html")
        #expect(phone.lived.count == 8)
        phone.openLive("a file")
        #expect(phone.lived["/d/2.html"] == nil)
        #expect(phone.lived["/d/1.html"] == .opening && phone.lived["a file"] == .opening)
        #expect(phone.lived.count == 8)
        // Back on Home it runs again, in the place of the next.
        phone.closeLive("a file")
        phone.showWidget("/d/2.html")
        #expect(phone.lived.count == 8)
    }

    @Test func aWidgetTakenOffOnTheComputerStopsHere() {
        let phone = Phone()
        phone.tookHome([page("/d/A.html"), page("/d/B.html")])
        phone.showWidget("/d/A.html")
        phone.showWidget("/d/B.html")
        phone.tookHome([page("/d/B.html")])
        #expect(phone.home?.map(\.path) == ["/d/B.html"])
        #expect(phone.lived["/d/A.html"] == nil && phone.lived["/d/B.html"] == .opening)
        #expect(phone.widgetsRun == ["/d/B.html"])
    }

    @Test func aPageOpensOneThingForEachPressAndNothingByItself() throws {
        var opened: [String] = []
        let web = LiveWeb(page: try live, phone: Phone()) { opened.append($0) }
        let asks = #"{"type":"open","path":"/Tasks/To do.html"}"#
        web.said(asks)
        #expect(opened.isEmpty)
        web.press()
        web.said(#"{"type":"error","text":"not this"}"#)
        web.said(asks)
        web.said(asks)
        #expect(opened == ["/Tasks/To do.html"])
    }
}
