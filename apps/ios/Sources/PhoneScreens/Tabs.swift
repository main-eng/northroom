import Foundation
import PhoneLink
import SwiftUI

/// One tab of the phone's bar.
public struct BarTab: Codable, Hashable, Identifiable, Sendable {
    enum What: Codable, Hashable, Sendable {
        case home, inbox, files
        /// A page of the computer's Home after its first, by the paths of the widgets on it.
        case page([String])
        /// A file of the drive, by its path from the top.
        case file(String)
    }

    public var id = UUID().uuidString
    var what: What
    /// The name the person gave it.
    var name: String?
    /// The symbol the person gave it.
    var symbol: String?
    /// The widgets it shows in the order the person put them, by their paths.
    var order: [String]?
    /// The widgets it leaves out, by their paths: they stay on the computer's Home.
    var without: [String]?
    /// It is kept, but not in the bar.
    var hidden = false

    static let home = BarTab(id: "home", what: .home)
    static let inbox = BarTab(id: "inbox", what: .inbox)
    static let files = BarTab(id: "files", what: .files)
    static func file(_ path: String) -> BarTab { BarTab(id: "file:\(path)", what: .file(path)) }

    /// The paths of the widgets it shows, for a page of Home.
    var widgets: [String]? {
        if case .page(let paths) = what { paths } else { nil }
    }

    /// Whether it can be taken out of the bar. Home has what is in no other tab, and is where the
    /// bar is changed; the inbox is where agents are talked to, and says when one waits.
    var canGo: Bool { what != .home && what != .inbox }

    var title: String { name ?? ownName }
    /// An agent may name a symbol there is none of.
    var icon: String { symbol.flatMap { BarTab.isSymbol($0) ? $0 : nil } ?? ownSymbol }

    /// What it is called until the person names it: a page of Home by its one widget, or by the
    /// folder all of its widgets are in.
    var ownName: String {
        switch what {
        case .home: return "Home"
        case .inbox: return "Inbox"
        case .files: return "Files"
        case .file(let path): return BarTab.name(of: path)
        case .page(let paths):
            if paths.count == 1 { return BarTab.name(of: paths[0]) }
            let folders = Set(paths.map { ($0 as NSString).deletingLastPathComponent })
            guard folders.count == 1, let folder = folders.first else { return "Page" }
            return (folder as NSString).lastPathComponent
        }
    }

    private static func name(of path: String) -> String {
        let name = ((path as NSString).lastPathComponent as NSString).deletingPathExtension
        let word = " widget"
        return name.lowercased().hasSuffix(word) ? String(name.dropLast(word.count)) : name
    }

    private var ownSymbol: String {
        switch what {
        case .home: return "house"
        case .inbox: return "tray"
        case .files: return "folder"
        case .file, .page:
            let name = title.lowercased()
            let named = BarTab.symbolsByWord.first { words, _ in words.contains(where: name.contains) }
            if let named { return named.symbol }
            return widgets == nil ? "doc.text" : "square.grid.2x2"
        }
    }

    /// What a page is most likely for, by a word in its name. Any other gets a plain symbol.
    private static let symbolsByWord: [(words: [String], symbol: String)] = [
        (["trad", "stock", "market", "invest"], "chart.line.uptrend.xyaxis"),
        (["to do", "to-do", "todo", "task"], "checklist"),
        (["financ", "money", "budget", "bank"], "dollarsign.circle"),
        (["watch", "video", "film"], "play.rectangle"),
        (["calendar", "schedule"], "calendar"),
        (["read", "book"], "book"),
        (["idea"], "lightbulb"),
    ]

    private static func isSymbol(_ name: String) -> Bool {
        #if os(iOS)
            UIImage(systemName: name) != nil
        #else
            NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil
        #endif
    }

    /// The symbols to choose from.
    static let symbols = [
        "square.grid.2x2", "chart.line.uptrend.xyaxis", "checklist", "dollarsign.circle",
        "play.rectangle", "calendar", "book", "lightbulb", "briefcase", "cart", "heart", "star",
        "flag", "bell", "bolt", "clock", "map", "music.note", "photo", "gamecontroller",
        "graduationcap", "hammer", "leaf", "person.2", "house", "tray", "folder", "doc.text",
    ]
}

/// The phone's bar. Each page of the computer's Home after the first gets a tab by itself. Which
/// of them stay, in what order, under what name, and which files stand beside them is said in a
/// file of the drive (`TabsFile`), which the person changes here and their agents there.
public struct Bar: Codable, Equatable, Sendable {
    /// The most tabs an iPhone shows: it puts any more behind one called More.
    static let most = 5

    private(set) var tabs: [BarTab] = [.home, .inbox, .files]
    /// What has no tab and can be given one. The widgets of such a page stand on Home.
    private(set) var off: [BarTab] = []
    /// What the file says; `nil` while there is none, and the bar follows Home alone.
    private var said: [BarTab]?
    /// The pages of Home after its first, each as the paths of its widgets.
    private var pages: [[String]] = []

    var isFull: Bool { tabs.count >= Bar.most }

    /// The computer said what is pinned to its Home.
    mutating func take(_ widgets: [PinnedPage]) {
        let numbers = Set(widgets.map(\.cells.page)).sorted().dropFirst()
        pages = numbers.map { number in
            widgets.filter { $0.cells.page == number }.map(\.path).sorted()
        }
        lay()
    }

    /// The file says `entries`, or is not there.
    mutating func take(file entries: [BarTab]?) {
        let known = (said ?? []) + tabs + off
        said = entries.map { entries in
            var kept: [BarTab] = []
            for var entry in entries where !kept.contains(where: { $0.what == entry.what }) {
                // The tab in sight stays in sight.
                let same =
                    known.first { $0.what == entry.what }
                    ?? known.first { !Set($0.widgets ?? []).isDisjoint(with: entry.widgets ?? []) }
                if let same, !kept.contains(where: { $0.id == same.id }) { entry.id = same.id }
                kept.append(entry)
            }
            return kept
        }
        lay()
    }

    /// What the file is to say for the bar to be as it is. A page that is not there now, as when
    /// its widgets are off Home for a while, keeps its name.
    var entries: [BarTab] {
        let here = Set((tabs + off).map(\.id))
        return tabs + off + (said ?? []).filter { $0.widgets != nil && !here.contains($0.id) }
    }

    /// Makes the tabs of what the file and Home say.
    private mutating func lay() {
        let before = tabs + off
        // Its number changes when a page before it goes, so a page is known again by its widgets:
        // those the file names, and those it had when it was last seen.
        var known: [(tab: BarTab, paths: Set<String>)] = (said ?? []).compactMap { tab in
            guard let paths = tab.widgets else { return nil }
            let last = before.first { $0.id == tab.id }?.widgets ?? []
            return (tab, Set(paths + last))
        }
        var found = Bar.matched(known, pages, besides: [:])
        let inFile = Set(found.values.map(\.id))
        known = before.filter { tab in !known.contains { $0.tab.id == tab.id } }
            .compactMap { tab in tab.widgets.map { (BarTab(id: tab.id, what: tab.what), Set($0)) } }
        found = Bar.matched(known, pages, besides: found)
        let now = pages.indices.map { found[$0] ?? BarTab(what: .page(pages[$0])) }

        if let said {
            let byID = Dictionary(now.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            var all = said.compactMap { $0.widgets == nil ? $0 : byID[$0.id] }
            // An agent that wrote the file may have left out or hidden what always stays.
            for at in all.indices where !all[at].canGo { all[at].hidden = false }
            if !all.contains(where: { $0.what == .home }) { all.insert(.home, at: 0) }
            if !all.contains(where: { $0.what == .inbox }) { all.append(.inbox) }
            tabs = all.filter { !$0.hidden }
            off = all.filter(\.hidden)
            for page in now where !inFile.contains(page.id) {
                if isFull {
                    off.append(page)
                } else {
                    tabs.insert(page, at: tabs.firstIndex { $0.what == .inbox } ?? tabs.endIndex)
                }
            }
            while tabs.count > Bar.most, let last = tabs.lastIndex(where: \.canGo) {
                off.insert(tabs.remove(at: last), at: 0)
            }
            if !all.contains(where: { $0.what == .files }) { off.append(.files) }
        } else {
            tabs = [.home] + now + [.inbox, .files]
            off = []
            // Files can be opened from Home, so it makes room first.
            if tabs.count > Bar.most { off = [tabs.removeLast()] }
            while tabs.count > Bar.most { off.insert(tabs.remove(at: tabs.count - 2), at: 1) }
        }
        for at in tabs.indices { tabs[at].hidden = false }
        for at in off.indices { off[at].hidden = true }
    }

    /// Which of `known` each of `pages` is, by the most widgets they share, as the tab is now.
    /// Those in `found` are known already.
    private static func matched(
        _ known: [(tab: BarTab, paths: Set<String>)], _ pages: [[String]], besides found: [Int: BarTab]
    ) -> [Int: BarTab] {
        var pairs: [(tab: Int, page: Int, shared: Int)] = []
        for (tab, one) in known.enumerated() {
            for (page, paths) in pages.enumerated() where found[page] == nil {
                let shared = one.paths.intersection(paths).count
                if shared > 0 { pairs.append((tab, page, shared)) }
            }
        }
        pairs.sort { ($1.shared, $0.page, $0.tab) < ($0.shared, $1.page, $1.tab) }
        var found = found
        var used: Set<Int> = []
        for pair in pairs where found[pair.page] == nil && !used.contains(pair.tab) {
            var tab = known[pair.tab].tab
            tab.what = .page(pages[pair.page])
            found[pair.page] = tab
            used.insert(pair.tab)
        }
        return found
    }

    /// Those of `widgets` that `tab` shows. Home has all that are in no other tab.
    func widgets(of tab: BarTab, among widgets: [PinnedPage]) -> [PinnedPage] {
        let without = Set(tab.without ?? [])
        let widgets = widgets.filter { !without.contains($0.path) }
        if let paths = tab.widgets { return widgets.filter { paths.contains($0.path) } }
        let elsewhere = Set(tabs.flatMap { $0.widgets ?? [] })
        return widgets.filter { !elsewhere.contains($0.path) }
    }

    // MARK: What the person changes

    // Each is said in the file next (`Phone.changeTabs`), which is where it is kept.

    /// Puts the tabs in the order of `ids`. One that is not among them stands after those.
    mutating func order(_ ids: [String]) {
        let place = { (tab: BarTab) in ids.firstIndex(of: tab.id) ?? ids.count }
        tabs.sort { place($0) < place($1) }
        said = entries
    }

    /// Takes the tab `id` out. The file or the page stays where it is.
    mutating func remove(_ id: String) {
        guard let at = tabs.firstIndex(where: { $0.id == id }), tabs[at].canGo else { return }
        var gone = tabs.remove(at: at)
        gone.hidden = true
        if case .file = gone.what {} else { off.append(gone) }
        said = entries
    }

    /// Gives what has no tab its tab.
    mutating func add(_ id: String) {
        guard !isFull, let at = off.firstIndex(where: { $0.id == id }) else { return }
        var back = off.remove(at: at)
        back.hidden = false
        tabs.append(back)
        said = entries
    }

    /// Gives the file at `path`, from the top of the drive, a tab, unless it has one.
    mutating func add(file path: String) {
        guard !isFull, !tabs.contains(where: { $0.what == .file(path) }) else { return }
        off.removeAll { $0.what == .file(path) }
        tabs.append(.file(path))
        said = entries
    }

    /// Names the tab `id`: its own name again when `name` is empty.
    mutating func name(_ id: String, _ name: String) {
        guard let at = tabs.firstIndex(where: { $0.id == id }) else { return }
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let given = name.isEmpty ? nil : name
        guard tabs[at].name != given else { return }
        tabs[at].name = given
        said = entries
    }

    /// Puts the widgets of the tab `id` in the order of `paths`.
    mutating func arrange(_ id: String, _ paths: [String]) {
        guard let at = tabs.firstIndex(where: { $0.id == id }), tabs[at].order != paths else { return }
        tabs[at].order = paths
        said = entries
    }

    mutating func symbol(_ id: String, _ symbol: String) {
        guard let at = tabs.firstIndex(where: { $0.id == id }) else { return }
        tabs[at].symbol = symbol
        said = entries
    }
}
