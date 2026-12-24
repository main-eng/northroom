import Foundation
import PhoneLink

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

    static let home = BarTab(id: "home", what: .home)
    static let inbox = BarTab(id: "inbox", what: .inbox)
    static let files = BarTab(id: "files", what: .files)

    /// The paths of the widgets it shows, for a page of Home.
    var widgets: [String]? {
        if case .page(let paths) = what { paths } else { nil }
    }

    /// Whether it can be taken out of the bar. Without the inbox an agent that waits for the
    /// person is not seen, and Home is where the bar is changed.
    var canGo: Bool { what != .home && what != .inbox }

    var title: String { name ?? ownName }
    var icon: String { symbol ?? ownSymbol }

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

    /// The symbols to choose from.
    static let symbols = [
        "square.grid.2x2", "chart.line.uptrend.xyaxis", "checklist", "dollarsign.circle",
        "play.rectangle", "calendar", "book", "lightbulb", "briefcase", "cart", "heart", "star",
        "flag", "bell", "bolt", "clock", "map", "music.note", "photo", "gamecontroller",
        "graduationcap", "hammer", "leaf", "person.2", "house", "tray", "folder", "doc.text",
    ]
}

/// The phone's bar. The computer says which pages its Home has, and each gets a tab by itself.
/// Which of them stay, in what order, under what name, and which files stand beside them is the
/// person's to say, on this phone.
public struct Bar: Codable, Equatable, Sendable {
    /// The most tabs an iPhone shows: it puts any more behind one called More.
    static let most = 5

    private(set) var tabs: [BarTab] = [.home, .inbox, .files]
    /// The pages and Files that have no tab. The widgets of such a page stand on Home.
    private(set) var off: [BarTab] = []
    /// The tabs of pages that are not there now, as when the computer shows another drive. One
    /// that comes back has its name and its symbol again.
    private var away: [BarTab] = []
    /// Whether the person chose what is in the bar. Until then it follows the computer.
    private var arranged = false

    var isFull: Bool { tabs.count >= Bar.most }

    /// The computer said what is pinned to its Home. A page is known again by the widgets it
    /// shares with what it was, since its number changes when one before it goes.
    mutating func take(_ widgets: [PinnedPage]) {
        let numbers = Set(widgets.map(\.cells.page)).sorted().dropFirst()
        let pages = numbers.map { number in
            widgets.filter { $0.cells.page == number }.map(\.path).sorted()
        }
        let known = (tabs + off + away).filter { $0.widgets != nil }
        var pairs: [(tab: Int, page: Int, shared: Int)] = []
        for (tab, kept) in known.enumerated() {
            for (page, paths) in pages.enumerated() {
                let shared = Set(paths).intersection(kept.widgets ?? []).count
                if shared > 0 { pairs.append((tab, page, shared)) }
            }
        }
        pairs.sort { ($1.shared, $0.page, $0.tab) < ($0.shared, $1.page, $1.tab) }
        var found: [Int: BarTab] = [:]
        var used: Set<Int> = []
        for pair in pairs where found[pair.page] == nil && !used.contains(pair.tab) {
            var tab = known[pair.tab]
            tab.what = .page(pages[pair.page])
            found[pair.page] = tab
            used.insert(pair.tab)
        }
        let now = pages.indices.map { found[$0] ?? BarTab(what: .page(pages[$0])) }
        lay(now)
        let here = Set(now.map(\.id))
        away = known.filter { !here.contains($0.id) }
    }

    /// Puts the pages `now`, in their order on the computer, into the bar.
    private mutating func lay(_ now: [BarTab]) {
        guard arranged else {
            tabs = [.home] + now + [tab("inbox") ?? .inbox, tab("files") ?? .files]
            tabs[0] = tab("home") ?? .home
            off = []
            // Files can be opened from Home, so it makes room first.
            if tabs.count > Bar.most { off = [tabs.removeLast()] }
            while tabs.count > Bar.most { off.insert(tabs.remove(at: tabs.count - 2), at: 1) }
            return
        }
        let byID = Dictionary(uniqueKeysWithValues: now.map { ($0.id, $0) })
        let known = Set((tabs + off).map(\.id))
        let still = { (tab: BarTab) in tab.widgets == nil ? tab : byID[tab.id] }
        tabs = tabs.compactMap(still)
        off = off.compactMap(still)
        for page in now where !known.contains(page.id) {
            if isFull {
                off.append(page)
            } else {
                tabs.insert(page, at: tabs.firstIndex { $0.what == .inbox } ?? tabs.endIndex)
            }
        }
    }

    /// The tab `id`, in the bar or out of it.
    private func tab(_ id: String) -> BarTab? { (tabs + off).first { $0.id == id } }

    /// Those of `widgets` that `tab` shows. Home has all that are in no other tab.
    func widgets(of tab: BarTab, among widgets: [PinnedPage]) -> [PinnedPage] {
        if let paths = tab.widgets { return widgets.filter { paths.contains($0.path) } }
        let elsewhere = Set(tabs.flatMap { $0.widgets ?? [] })
        return widgets.filter { !elsewhere.contains($0.path) }
    }

    // MARK: What the person changes

    mutating func move(from: IndexSet, to: Int) {
        arranged = true
        let moved = from.map { tabs[$0] }
        let before = from.count { $0 < to }
        for index in from.sorted(by: >) { tabs.remove(at: index) }
        tabs.insert(contentsOf: moved, at: to - before)
    }

    /// Takes the tab `id` out. The file or the page stays where it is.
    mutating func remove(_ id: String) {
        guard let at = tabs.firstIndex(where: { $0.id == id }), tabs[at].canGo else { return }
        arranged = true
        let gone = tabs.remove(at: at)
        if case .file = gone.what { return }
        off.append(gone)
    }

    /// Gives a page or Files its tab.
    mutating func add(_ id: String) {
        guard !isFull, let at = off.firstIndex(where: { $0.id == id }) else { return }
        arranged = true
        tabs.append(off.remove(at: at))
    }

    /// Gives the file at `path`, from the top of the drive, a tab, unless it has one.
    mutating func add(file path: String) {
        guard !isFull, !tabs.contains(where: { $0.what == .file(path) }) else { return }
        arranged = true
        tabs.append(BarTab(what: .file(path)))
    }

    /// Names the tab `id`: its own name again when `name` is empty.
    mutating func name(_ id: String, _ name: String) {
        guard let at = tabs.firstIndex(where: { $0.id == id }) else { return }
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        tabs[at].name = name.isEmpty ? nil : name
    }

    mutating func symbol(_ id: String, _ symbol: String) {
        guard let at = tabs.firstIndex(where: { $0.id == id }) else { return }
        tabs[at].symbol = symbol
    }
}
