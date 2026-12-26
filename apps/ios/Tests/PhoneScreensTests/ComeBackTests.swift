import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// Coming back to the app: what stood on screen stays, and what is wanted first is asked for with
/// the greeting.
@MainActor
struct ComeBackTests {
    private func page(_ live: String, rules: String = "none") throws -> LivePage {
        let told =
            #"{"type":"live","file":"f","live":"\#(live)","entry":"nr://files/A.html","scripts":[],"rules":{"name":"\#(rules)","list":"[]"},"schemes":["nr","about"],"web":{"video":false,"sound":false,"windows":false,"fullscreen":false,"airplay":false},"told":""}"#
        guard case .live(_, let page)? = Tell(Data(told.utf8)) else { throw CocoaError(.coderReadCorrupt) }
        return page
    }

    /// Every link has its own names for the pages the computer runs. A web view made for each took
    /// half a second to show what was there before.
    @Test func aPageRunAnewStaysInItsWebView() throws {
        let phone = Phone()
        let web = LiveWeb(page: try page("l1"), phone: phone) { _ in }
        web.run(try page("l2"))
        #expect(web.page.live == "l2")
        #expect(phone.liveViews["l2"]?.view === web)
        #expect(try page("l1").setting == page("l2").setting)
        // One under other rules is another web view: these are fixed as it is made.
        #expect(try page("l1").setting != page("l2", rules: "others").setting)
    }

    @Test func whatIsInSightIsAskedForWithTheGreeting() {
        let phone = Phone()
        phone.can = []
        phone.widget("/d/A.html", is: .near)
        phone.widget("/d/B.html", is: .inSight)
        // Nothing is known yet of what a computer takes that was never reached.
        #expect(phone.wantedFirst.asks == [])
        phone.can = ["folders", "live"]
        let wanted = phone.wantedFirst
        #expect(wanted.asks == [.live(file: "/d/B.html"), .live(file: "/d/A.html"), .folders([""])])
        #expect(wanted.live == ["/d/A.html", "/d/B.html"] && wanted.folders == [])
    }

    /// Reaching the computer takes a blink: what stands on screen is only marked as old once that
    /// took longer.
    @Test func theComputerLagsNoMoreOnceItIsReached() {
        let phone = Phone()
        phone.lags = true
        phone.state = .connecting
        #expect(phone.lags)
        phone.state = .connected
        #expect(!phone.lags)
    }
}
