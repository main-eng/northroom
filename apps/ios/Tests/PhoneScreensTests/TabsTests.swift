import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// The phone's bar: what it holds by itself, what the person changes, and that a page keeps its
/// tab while the computer's Home changes.
struct TabsTests {
    private func widget(_ path: String, on page: Int) -> PinnedPage {
        PinnedPage(path: path, cells: .init(page: page, x: 0, y: 0, width: 12, height: 8))
    }

    /// Home with the widgets of each page, in order.
    private func home(_ pages: [String]...) -> [PinnedPage] {
        pages.enumerated().flatMap { number, paths in paths.map { widget($0, on: number) } }
    }

    private func titles(_ bar: Bar) -> [String] { bar.tabs.map(\.title) }

    private let first = ["/d/Clock.html"]
    private let trading = ["/d/Trading Desk/Brief.html", "/d/Trading Desk/Trade today.html"]

    @Test func eachPageOfHomeAfterTheFirstGetsATab() {
        var bar = Bar()
        #expect(titles(bar) == ["Home", "Inbox", "Files"])
        let home = home(first, trading, ["/d/Tasks/To do widget.html"])
        bar.take(home)
        #expect(titles(bar) == ["Home", "Trading Desk", "To do", "Inbox", "Files"])
        #expect(bar.tabs.map(\.icon) == ["house", "chart.line.uptrend.xyaxis", "checklist", "tray", "folder"])
        #expect(bar.widgets(of: bar.tabs[0], among: home).map(\.path) == first)
        #expect(bar.widgets(of: bar.tabs[1], among: home).map(\.path) == trading)
    }

    /// An iPhone puts a sixth tab behind one called More. What has no tab is still on Home.
    @Test func thereAreNeverMoreThanFiveAndNothingIsLost() {
        var bar = Bar()
        let four = home(first, ["/d/A.html"], ["/d/B.html"], ["/d/C.html"])
        bar.take(four)
        #expect(titles(bar) == ["Home", "A", "B", "C", "Inbox"])
        #expect(bar.off.map(\.title) == ["Files"])
        let five = home(first, ["/d/A.html"], ["/d/B.html"], ["/d/C.html"], ["/d/D.html"])
        bar.take(five)
        #expect(titles(bar) == ["Home", "A", "B", "C", "Inbox"])
        #expect(bar.off.map(\.title) == ["Files", "D"])
        #expect(bar.widgets(of: bar.tabs[0], among: five).map(\.path) == first + ["/d/D.html"])
        bar.add(file: "Notes/Plan.md")
        bar.add("files")
        #expect(bar.tabs.count == Bar.most)
        // With room again they are back by themselves.
        bar.take(home(first, ["/d/D.html"]))
        #expect(titles(bar) == ["Home", "D", "Inbox", "Files"] && bar.off.isEmpty)
    }

    /// A page's number changes when one before it goes, and its widgets come and go.
    @Test func aPageKeepsItsNameWhileHomeChanges() throws {
        var bar = Bar()
        bar.take(home(first, ["/d/A.html"], trading))
        let id = try #require(bar.tabs.first { $0.title == "Trading Desk" }).id
        bar.name(id, "  Markets ")
        bar.symbol(id, "bolt")
        bar.take(home(first, trading + ["/d/New.html"]))
        #expect(titles(bar) == ["Home", "Markets", "Inbox", "Files"])
        #expect(bar.tabs[1].id == id && bar.tabs[1].icon == "bolt")
        #expect(bar.tabs[1].widgets?.count == 3)
        // Another drive has other pages. Back on this one, it is as it was.
        bar.take(home(["/e/X.html"], ["/e/Y.html"]))
        #expect(titles(bar) == ["Home", "Y", "Inbox", "Files"])
        bar.take([])
        #expect(titles(bar) == ["Home", "Inbox", "Files"])
        bar.take(home(first, trading))
        #expect(titles(bar) == ["Home", "Markets", "Inbox", "Files"] && bar.tabs[1].id == id)
        bar.name(id, " ")
        #expect(bar.tabs[1].title == "Trading Desk")
    }

    /// Two pages made one, and apart again: the one that stayed keeps its tab.
    @Test func twoPagesMadeOneLeaveOneTab() {
        var bar = Bar()
        bar.take(home(first, ["/d/A.html"], ["/d/B.html"]))
        let (a, b) = (bar.tabs[1].id, bar.tabs[2].id)
        bar.take(home(first, ["/d/A.html", "/d/B.html"]))
        #expect(bar.tabs.map(\.id) == ["home", a, "inbox", "files"])
        bar.take(home(first, ["/d/A.html"], ["/d/B.html"]))
        #expect(bar.tabs.map(\.id) == ["home", a, b, "inbox", "files"])
    }

    @Test func whatThePersonArrangedStays() {
        var bar = Bar()
        let home = home(first, trading, ["/d/A.html"])
        bar.take(home)
        // Files before the pages.
        bar.move(from: [4], to: 1)
        #expect(titles(bar) == ["Home", "Files", "Trading Desk", "A", "Inbox"])
        bar.move(from: [1], to: 3)
        #expect(titles(bar) == ["Home", "Trading Desk", "Files", "A", "Inbox"])
        let page = bar.tabs[3].id
        bar.remove(page)
        bar.add(file: "Notes/Plan.md")
        bar.add(file: "Notes/Plan.md")
        bar.take(home)
        #expect(titles(bar) == ["Home", "Trading Desk", "Files", "Inbox", "Plan"])
        #expect(bar.off.map(\.id) == [page])
        #expect(bar.widgets(of: bar.tabs[0], among: home).map(\.path) == first + ["/d/A.html"])
        // A full bar takes a new page in only as one to add.
        bar.take(home + [widget("/d/New.html", on: 3)])
        #expect(bar.tabs.count == 5 && bar.off.map(\.title) == ["A", "New"])
        // A file is not kept as one to add: it is still in the drive.
        bar.remove(bar.tabs[4].id)
        #expect(bar.off.count == 2)
        bar.add(page)
        #expect(titles(bar) == ["Home", "Trading Desk", "Files", "Inbox", "A"])
    }

    @Test func homeAndTheInboxCantBeTakenOut() {
        var bar = Bar()
        bar.remove("home")
        bar.remove("inbox")
        bar.remove("files")
        #expect(titles(bar) == ["Home", "Inbox"] && bar.off.map(\.id) == ["files"])
    }

    @Test func theBarIsReadBackAsItWasKept() throws {
        var bar = Bar()
        bar.take(home(first, trading))
        bar.name(bar.tabs[1].id, "Markets")
        bar.add(file: "Notes/Plan.md")
        #expect(try JSONDecoder().decode(Bar.self, from: JSONEncoder().encode(bar)) == bar)
    }
}
