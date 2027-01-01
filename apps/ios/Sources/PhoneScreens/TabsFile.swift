import Foundation
import PhoneLink

/// The file that says what is in the phone's bar, at the top of the drive. It is the one place
/// that says so: the phone follows it as it changes, whoever wrote it, and writes what the person
/// changes here into it. While there is none, the bar follows the computer's Home alone. Its name
/// begins with a dot, so it is hidden among the person's own files.
struct TabsFile: Codable {
    static let name = ".phone-tabs.json"

    private var about: String?
    private var tabs: [Entry]

    private struct Entry: Codable {
        var show: Show
        var name: String?
        var icon: String?
        var order: [String]?
        var without: [String]?
        var hidden: Bool?
    }

    private enum Show: Codable {
        case one(String)
        case widgets([String])

        init(from decoder: Decoder) throws {
            let value = try decoder.singleValueContainer()
            if let one = try? value.decode(String.self) {
                self = .one(one)
            } else {
                self = .widgets(try value.decode([String].self))
            }
        }

        func encode(to encoder: Encoder) throws {
            var value = encoder.singleValueContainer()
            switch self {
            case .one(let one): try value.encode(one)
            case .widgets(let paths): try value.encode(paths)
            }
        }
    }

    /// Said in the file, for the person or the agent that opens it.
    private static let about =
        "The tabs of Northroom on the phone, which follows this file as it changes. \"show\" is home, "
        + "inbox, files, the path of a file from this folder, or a list of widgets, for the page of "
        + "Home they are pinned to. \"name\" and \"icon\" (the name of an SF Symbol) can be left out, and "
        + "\"order\", the widgets of home or of a page from the top down, and \"without\", those of them the "
        + "phone leaves out. With \"hidden\": true it is "
        + "not in the bar, which holds five, home and inbox always among them."

    /// The tabs `data` says, for a drive whose top is at `top`. `nil` when it can't be read.
    static func tabs(in data: Data, top: String) -> [BarTab]? {
        guard let file = try? JSONDecoder().decode(TabsFile.self, from: data) else { return nil }
        func whole(_ path: String) -> String { path.hasPrefix("/") ? path : "\(top)/\(path)" }
        return file.tabs.map { entry in
            var tab: BarTab
            switch entry.show {
            case .widgets(let paths):
                tab = BarTab(what: .page(paths.map(whole).sorted()))
            case .one(let word):
                switch word.lowercased() {
                case "home": tab = .home
                case "inbox": tab = .inbox
                case "files": tab = .files
                default: tab = .file(inDrive(word, top: top))
                }
            }
            tab.name = entry.name.flatMap { $0.isEmpty ? nil : $0 }
            tab.symbol = entry.icon
            tab.order = entry.order?.map(whole)
            tab.without = entry.without?.map(whole)
            tab.hidden = entry.hidden ?? false
            return tab
        }
    }

    /// The file that says `tabs`: a line for each, so it reads as the list it is.
    static func data(of tabs: [BarTab], top: String) -> Data {
        let writer = JSONEncoder()
        writer.outputFormatting = [.withoutEscapingSlashes, .sortedKeys]
        func line(_ value: some Encodable) -> String {
            // Words and lists of words always encode.
            String(decoding: (try? writer.encode(value)) ?? Data(), as: UTF8.self)
        }
        let lines = tabs.map { tab in
            let show: Show =
                switch tab.what {
                case .home: .one("home")
                case .inbox: .one("inbox")
                case .files: .one("files")
                case .file(let path): .one(path)
                case .page(let paths): .widgets(paths.map { inDrive($0, top: top) })
                }
            return "    "
                + line(
                    Entry(
                        show: show, name: tab.name, icon: tab.symbol,
                        order: tab.order?.map { inDrive($0, top: top) },
                        without: tab.without?.map { inDrive($0, top: top) }, hidden: tab.hidden ? true : nil))
        }
        let text = """
            {
              "about": \(line(about)),
              "tabs": [
            \(lines.joined(separator: ",\n"))
              ]
            }

            """
        return Data(text.utf8)
    }

    /// `path` from the drive's top, when it is in the drive.
    private static func inDrive(_ path: String, top: String) -> String {
        path.hasPrefix(top + "/") ? String(path.dropFirst(top.count + 1)) : path
    }
}

/// What the phone knows of the file.
struct TabsFollowed {
    /// The path of the drive's top on the computer, once it has listed it.
    var top: String?
    /// The file as the computer listed it last; `nil` when it is not there.
    var listed: Stamp?
    /// The file as the bar is.
    var taken: Stamp?
    /// It is there and can't be read.
    var broken = false
    /// What the person changed while it was read, to be made again on what it says.
    var held: [(inout Bar) -> Void] = []

    var file: String? { top.map { "\($0)/\(TabsFile.name)" } }
}

extension Phone {
    /// Whether the bar can be changed here now. What it is stands on the computer, so not while
    /// that is away, nor over a file that says something this can't read.
    var changesTabs: Bool {
        state == .connected && canWrite && tabsFollowed.top != nil && !tabsFollowed.broken
    }

    /// The person changes the bar: it shows at once, and is written into the file as it was last
    /// read. While that is still on its way, the change waits for it (`takeTabs`).
    func changeTabs(_ change: @escaping (inout Bar) -> Void) {
        guard changesTabs, let file = tabsFollowed.file else { return }
        var now = bar
        change(&now)
        guard now != bar else { return }
        bar = now
        if saves[file] != .saving, tabsFollowed.taken != tabsFollowed.listed {
            tabsFollowed.held.append(change)
        } else {
            writeTabs()
        }
    }

    private func writeTabs() {
        guard let top = tabsFollowed.top, let file = tabsFollowed.file else { return }
        // What a lost link has it say again (`resumeChanges`).
        if saves[file] != .saving { stamps[file] = tabsFollowed.taken }
        save(
            TabsFile.data(of: bar.entries, top: top), as: file, was: tabsFollowed.taken,
            isNew: tabsFollowed.listed == nil)
    }

    /// The computer listed the top of the drive.
    func tookTop(at top: String, holding all: [Listed]) {
        // The computer shows another drive, which has a file of its own.
        if tabsFollowed.top != top { tabsFollowed = TabsFollowed(top: top) }
        tabsFollowed.listed = all.first { $0.name == TabsFile.name }?.stamp
        followTabs()
    }

    /// Asks for the file when it is not as the bar is. One on its way from here is not read back.
    private func followTabs() {
        guard let file = tabsFollowed.file, saves[file] != .saving else { return }
        guard let listed = tabsFollowed.listed else {
            tabsFollowed.taken = nil
            tabsFollowed.broken = false
            takeTabs(nil)
            return
        }
        if listed != tabsFollowed.taken { send(.read(file: file, from: 0, length: Phone.pieceBytes)) }
    }

    /// The file came, as it is now or, if it was changed on the way, with another list to follow.
    func tookTabs(_ data: Data) {
        guard let file = tabsFollowed.file, let top = tabsFollowed.top, saves[file] != .saving else { return }
        tabsFollowed.taken = tabsFollowed.listed
        let tabs = TabsFile.tabs(in: data, top: top)
        tabsFollowed.broken = tabs == nil
        if let tabs { takeTabs(tabs) }
    }

    private func takeTabs(_ tabs: [BarTab]?) {
        var now = bar
        now.take(file: tabs)
        let said = now
        for change in tabsFollowed.held { change(&now) }
        tabsFollowed.held = []
        if now != bar { bar = now }
        if now != said { writeTabs() }
    }

    /// The computer answered a write of the file: it is as the bar is, or someone else had
    /// written it and it is read again.
    func wroteTabs(_ stamp: Stamp?) {
        guard let file = tabsFollowed.file, saves[file] != .saving else { return }
        let taken = saves[file] == .saved ? stamp : nil
        tabsFollowed.taken = taken
        if let taken, (tabsFollowed.listed?.changed ?? 0) <= taken.changed { tabsFollowed.listed = taken }
        if taken == nil, let stamp { tabsFollowed.listed = stamp }
        followTabs()
    }
}
