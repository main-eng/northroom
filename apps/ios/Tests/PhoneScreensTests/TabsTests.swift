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
        let a = bar.tabs[1].id
        bar.take(home(first, ["/d/A.html", "/d/B.html"]))
        #expect(bar.tabs.map(\.id) == ["home", a, "inbox", "files"])
        bar.take(home(first, ["/d/A.html"], ["/d/B.html"]))
        #expect(titles(bar) == ["Home", "A", "B", "Inbox", "Files"] && bar.tabs[1].id == a)
    }

    @Test func whatThePersonArrangedStays() {
        var bar = Bar()
        let home = home(first, trading, ["/d/A.html"])
        bar.take(home)
        // Files before the pages.
        bar.order([0, 4, 1, 2, 3].map { bar.tabs[$0].id })
        #expect(titles(bar) == ["Home", "Files", "Trading Desk", "A", "Inbox"])
        bar.order([0, 2, 1, 3, 4].map { bar.tabs[$0].id })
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

    /// Neither the person nor an agent that writes the file takes out Home or the inbox.
    @Test func homeAndTheInboxStay() {
        var bar = Bar()
        bar.remove("home")
        bar.remove("inbox")
        bar.remove("files")
        #expect(titles(bar) == ["Home", "Inbox"] && bar.off.map(\.id) == ["files"])
        bar.take(file: [])
        #expect(titles(bar) == ["Home", "Inbox"] && bar.off.map(\.id) == ["files"])
        var hidden = BarTab.inbox
        hidden.hidden = true
        bar.take(file: [hidden, .home, .files])
        #expect(titles(bar) == ["Inbox", "Home", "Files"] && bar.off.isEmpty)
    }

    /// What the person arranges here is what the file then says, and another phone reads.
    @Test func theFileSaysWhatTheBarIs() throws {
        var bar = Bar()
        let home = home(first, trading, ["/d/A.html"])
        bar.take(home)
        bar.name(bar.tabs[1].id, "Markets")
        bar.symbol(bar.tabs[1].id, "bolt")
        bar.remove("files")
        bar.add(file: "Tasks/To do.html")
        let data = TabsFile.data(of: bar.entries, top: "/d")
        let text = String(decoding: data, as: UTF8.self)
        #expect(
            text.contains(
                #"{"icon":"bolt","name":"Markets","show":["Trading Desk/Brief.html","Trading Desk/Trade today.html"]}"#
            ))
        #expect(text.contains(#"{"show":"Tasks/To do.html"}"#) && text.contains(#"{"hidden":true,"show":"files"}"#))
        var other = Bar()
        other.take(home)
        other.take(file: try #require(TabsFile.tabs(in: data, top: "/d")))
        #expect(titles(other) == titles(bar) && other.tabs.map(\.icon) == bar.tabs.map(\.icon))
        #expect(other.off.map(\.title) == ["Files"])
        // The same again changes nothing.
        let before = bar
        bar.take(file: TabsFile.tabs(in: data, top: "/d"))
        #expect(bar == before)
        // Without the file the bar follows Home alone.
        bar.take(file: nil)
        #expect(titles(bar) == ["Home", "Trading Desk", "A", "Inbox", "Files"])
    }

    /// The order of the widgets of Home and of a page goes into the file and comes back, and a page
    /// that has no tab for a while keeps its own.
    @Test func theFileSaysTheOrderOfTheWidgets() throws {
        var bar = Bar()
        let home = home(["/d/Clock.html", "/d/Tasks/To do.html"], trading)
        bar.take(home)
        let page = bar.tabs[1].id
        bar.arrange("home", ["/d/Tasks/To do.html", "/d/Clock.html"])
        bar.arrange(page, trading.reversed())
        let data = TabsFile.data(of: bar.entries, top: "/d")
        let text = String(decoding: data, as: UTF8.self)
        #expect(text.contains(#"{"order":["Tasks/To do.html","Clock.html"],"show":"home"}"#), "\(text)")
        #expect(text.contains(#""order":["Trading Desk/Trade today.html","Trading Desk/Brief.html"]"#), "\(text)")
        var other = Bar()
        other.take(home)
        other.take(file: try #require(TabsFile.tabs(in: data, top: "/d")))
        #expect(other.tabs.map(\.order) == bar.tabs.map(\.order))
        #expect(other.tabs[0].order == ["/d/Tasks/To do.html", "/d/Clock.html"])
        other.remove(other.tabs[1].id)
        other.add(page)
        other.add(try #require(other.off.first { $0.widgets != nil }).id)
        #expect(other.tabs.last?.order == trading.reversed())
        #expect(try JSONDecoder().decode(Bar.self, from: JSONEncoder().encode(bar)) == bar)
    }

    /// What the file has the phone leave out is on no screen of it, and stays left out when the person
    /// changes something else here. One pinned since shows.
    @Test func theFileLeavesWidgetsOut() throws {
        let links = "/d/Links.html"
        let pinned = home([links, "/d/Tasks/To do.html"], trading)
        let written = """
            {"tabs": [{"show": "home", "without": ["Tasks/To do.html", "Gone.html"]},
              {"show": ["Trading Desk/Brief.html"], "without": ["Trading Desk/Brief.html"]}]}
            """
        var bar = Bar()
        bar.take(pinned)
        bar.take(file: try #require(TabsFile.tabs(in: Data(written.utf8), top: "/d")))
        func shown(_ bar: Bar, _ at: Int, _ pinned: [PinnedPage]) -> [String] {
            bar.widgets(of: bar.tabs[at], among: pinned).map(\.path)
        }
        #expect(shown(bar, 0, pinned) == [links])
        #expect(shown(bar, 1, pinned) == ["/d/Trading Desk/Trade today.html"])
        #expect(shown(bar, 0, pinned + home(["/d/New.html"])) == [links, "/d/New.html"])

        bar.name(bar.tabs[1].id, "Markets")
        bar.arrange("home", [links])
        let data = TabsFile.data(of: bar.entries, top: "/d")
        var other = Bar()
        other.take(pinned)
        other.take(file: try #require(TabsFile.tabs(in: data, top: "/d")))
        #expect(shown(other, 0, pinned) == [links] && other.tabs[1].title == "Markets")
        #expect(String(decoding: data, as: UTF8.self).contains(#""without":["Tasks/To do.html","Gone.html"]"#))
        #expect(try JSONDecoder().decode(Bar.self, from: JSONEncoder().encode(bar)) == bar)
    }

    /// An agent writes the file by hand, and need not get all of it right.
    @Test func whatAnAgentWritesIsRead() throws {
        var bar = Bar()
        bar.take(home(first, trading))
        let id = bar.tabs[1].id
        let written = """
            {"tabs": [{"show": ["Trading Desk/Brief.html"], "name": "Markets", "icon": "no.such.symbol"},
              {"show": "Files"}, {"show": "Notes/Plan.md", "name": ""}, {"show": "Notes/Plan.md"}]}
            """
        bar.take(file: try #require(TabsFile.tabs(in: Data(written.utf8), top: "/d")))
        #expect(titles(bar) == ["Home", "Markets", "Files", "Plan", "Inbox"])
        #expect(bar.tabs[1].id == id && bar.tabs[1].widgets == trading)
        // There is no such symbol, so it has its own.
        #expect(bar.tabs[1].icon == "chart.line.uptrend.xyaxis")
        #expect(bar.off.isEmpty)
        #expect(TabsFile.tabs(in: Data(), top: "/d") == nil)
        #expect(TabsFile.tabs(in: Data(#"{"tabs":[{"show":3}]}"#.utf8), top: "/d") == nil)
    }

    /// More than five are asked for: what does not fit waits to be added.
    @Test func theFileMaySayTooMany() {
        var bar = Bar()
        bar.take(file: ["A", "B", "C", "D", "E"].map { .file("\($0).md") } + [.home])
        #expect(titles(bar) == ["A", "B", "C", "Home", "Inbox"])
        #expect(bar.off.map(\.title) == ["D", "E", "Files"])
    }

    @Test func theBarIsReadBackAsItWasKept() throws {
        var bar = Bar()
        bar.take(home(first, trading))
        bar.name(bar.tabs[1].id, "Markets")
        bar.add(file: "Notes/Plan.md")
        #expect(try JSONDecoder().decode(Bar.self, from: JSONEncoder().encode(bar)) == bar)
    }

    /// The computer lists the drive's top, with the tabs' file as of `changed`.
    private func listing(_ changed: Int?) throws -> Tell {
        let file = changed.map { #"{"name":".phone-tabs.json","size":9,"changed":\#($0)},"# } ?? ""
        let list = Data("[\(file){\"name\":\"Tasks\",\"folder\":true,\"size\":0,\"changed\":0}]".utf8)
        let packed = try (list as NSData).compressed(using: .zlib) as Data
        return .listing(folder: "", at: "/d", part: packed.base64EncodedString(), more: false)
    }

    /// The person and an agent change the tabs at once: what is in the file is what shows.
    @MainActor
    @Test func theFileWinsOverWhatIsChangedHere() throws {
        defer { Keep().bar = Bar() }
        let (phone, file) = (Phone(), "/d/.phone-tabs.json")
        let agents = Data(#"{"tabs":[{"show":"home"},{"show":"Agent.md"}]}"#.utf8)
        func came(_ data: Data) {
            phone.take(.bytes(file: file, picture: nil, from: 0, size: data.count, data))
        }
        #expect(!phone.changesTabs)
        phone.state = .connected
        phone.can = ["folders", "write"]
        phone.take(try listing(nil))
        #expect(phone.changesTabs)

        // The agent wrote the file first, so the computer keeps that one.
        phone.changeTabs { $0.add(file: "Mine.md") }
        #expect(titles(phone.bar) == ["Home", "Inbox", "Files", "Mine"])
        phone.take(try listing(5))
        came(agents)
        #expect(titles(phone.bar).last == "Mine", "one on its way is not written over by an older one")
        phone.take(.kept(file: file, Stamp(size: 9, changed: 5)))
        came(agents)
        #expect(titles(phone.bar) == ["Home", "Agent", "Inbox"])

        // A change of the person's after that is taken, and hearing of it changes nothing.
        phone.changeTabs { $0.add("files") }
        phone.take(.written(file: file, Stamp(size: 9, changed: 7)))
        phone.take(try listing(7))
        #expect(titles(phone.bar) == ["Home", "Agent", "Inbox", "Files"])
        #expect(phone.tabsFollowed.taken == phone.tabsFollowed.listed)

        // The agent's next one is heard of before the answer to the person's.
        phone.changeTabs { $0.remove("files") }
        phone.take(try listing(9))
        phone.take(.written(file: file, Stamp(size: 9, changed: 8)))
        #expect(phone.tabsFollowed.taken != phone.tabsFollowed.listed, "so it is asked for")
        came(agents)
        #expect(phone.tabsFollowed.taken == phone.tabsFollowed.listed)

        // One the computer could not write is not shown as if it had.
        phone.changeTabs { $0.add(file: "Mine.md") }
        phone.take(.noFile(file: file, picture: nil))
        came(agents)
        #expect(titles(phone.bar) == ["Home", "Agent", "Inbox"])
        came(Data("{".utf8))
        #expect(titles(phone.bar) == ["Home", "Agent", "Inbox"] && !phone.changesTabs)
        phone.take(try listing(nil))
        #expect(titles(phone.bar) == ["Home", "Inbox", "Files"] && phone.changesTabs)
    }

    /// The person goes on changing the tabs while what an agent wrote is on its way here: it is not
    /// written over unread, and neither's change is lost.
    @MainActor
    @Test func whatIsChangedWhileTheFileIsReadGoesIntoWhatItSays() throws {
        defer { Keep().bar = Bar() }
        let (phone, file) = (Phone(), "/d/.phone-tabs.json")
        let agents = Data(#"{"tabs":[{"show":"home"},{"show":"Agent.md"},{"show":"files"}]}"#.utf8)
        phone.state = .connected
        phone.can = ["folders", "write"]
        // As the app opens, the file is there and its bytes are not here yet.
        phone.take(try listing(5))
        phone.changeTabs { $0.name("files", "All") }
        phone.changeTabs { $0.order(["files", "inbox", "home"]) }
        #expect(titles(phone.bar) == ["All", "Inbox", "Home"])
        #expect(phone.saves[file] == nil && phone.saving[file] == nil, "nothing is written over it")
        phone.take(.bytes(file: file, picture: nil, from: 0, size: agents.count, agents))
        #expect(titles(phone.bar) == ["All", "Inbox", "Home", "Agent"])
        func written() throws -> [String] {
            let data = try #require(phone.saving[file])
            return try #require(TabsFile.tabs(in: data, top: "/d")).filter { !$0.hidden }.map(\.title)
        }
        #expect(try written() == ["All", "Inbox", "Home", "Agent"])
        #expect(phone.stamps[file] == Stamp(size: 9, changed: 5), "only over what was read")

        // An agent writes it again first, and the person types on before that is here.
        phone.take(.kept(file: file, Stamp(size: 9, changed: 7)))
        phone.changeTabs { $0.name("files", "Everything") }
        #expect(phone.saves[file] == .kept)
        phone.take(.bytes(file: file, picture: nil, from: 0, size: agents.count, agents))
        #expect(titles(phone.bar) == ["Home", "Agent", "Everything", "Inbox"])
        #expect(try written() == ["Home", "Agent", "Everything", "Inbox"])
        #expect(phone.stamps[file] == Stamp(size: 9, changed: 7))
        phone.take(.written(file: file, Stamp(size: 9, changed: 8)))
        #expect(phone.tabsFollowed.held.isEmpty && phone.saves[file] == .saved)
    }
}
