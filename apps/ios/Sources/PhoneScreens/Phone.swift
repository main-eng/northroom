import Foundation
import Observation
import PhoneLink

#if canImport(UIKit)
    import UIKit

    /// A decoded picture, as this system holds one.
    public typealias PlatformPicture = UIImage
#else
    import AppKit

    public typealias PlatformPicture = NSImage
#endif

/// Everything the screens show, and the one link to the computer behind it.
@MainActor
@Observable
public final class Phone {
    public enum State: Equatable {
        case connecting, connected, unreachable
    }

    /// A listed folder: its name and what is in it, or that it is gone.
    public enum Folder: Equatable {
        case listed(name: String, items: [Item])
        case gone
    }

    /// A file being brought to this device to show.
    public enum Fetch: Equatable {
        case fetching(received: Int, size: Int)
        /// The whole file, in this device's temporary folder.
        case ready(URL)
        case failed
    }

    /// Whether a file is shown as pages, once the computer has said.
    public enum Paged: Equatable {
        case pages(width: Double, height: Double, count: Int)
        case notPaged
    }

    /// Whether a file is shown as a table, once the computer has said.
    public enum Tabled: Equatable {
        case sheets([SheetHead])
        case notTable
    }

    /// One sheet of a file.
    public struct SheetKey: Hashable, Sendable {
        public var file: String
        public var sheet: Int
    }

    /// The rows one `rows` asks for.
    public static let rowsAsked = 100

    /// One picture on a file's pages.
    public struct PictureKey: Hashable, Sendable {
        public var file: String
        public var picture: Int
    }

    /// One page of a file.
    public struct PageKey: Hashable, Sendable {
        public var file: String
        public var page: Int
    }

    /// The bytes one `read` asks for.
    private static let pieceBytes = 1024 * 1024

    /// The key `folders` keeps the top of the drive under.
    public static let top = ""

    /// The computer this device is paired with. `nil` shows the scan screen.
    public private(set) var computer: Computer?
    public private(set) var state = State.connecting
    public private(set) var sessions: [Session] = []
    /// The watched terminal's screen, once the computer has sent it.
    public private(set) var screen: Screen?
    /// Set when the watched session ended.
    public private(set) var gone = false
    /// The session this device just started, for the sessions screen to open, once.
    public private(set) var started: String?
    /// The inbox, in the order its rows came: a row a session, a row a new file.
    public private(set) var notes: [Note] = []
    /// The folders whose new files the inbox tells of.
    public private(set) var followed: [Followed] = []
    /// The command that starts the person's agent in a terminal.
    public var agent: String {
        didSet { keep.agent = agent }
    }
    /// The folders listed so far, by id; the top of the drive is `Phone.top`. A folder that is
    /// no longer in the drive is `.gone`.
    public private(set) var folders: [String: Folder] = [:]
    /// The files fetched or on their way, by id.
    public private(set) var fetches: [String: Fetch] = [:]
    /// Which files are shown as tables, by id.
    public private(set) var tabled: [String: Tabled] = [:]
    /// The rows that have come of each sheet, by their number.
    public private(set) var rows: [SheetKey: [Int: [TableCell?]]] = [:]
    /// Which files are shown as pages, by id.
    public private(set) var paged: [String: Paged] = [:]
    /// What each page asked for draws.
    public private(set) var marks: [PageKey: [Mark]] = [:]
    /// The pictures on pages that have come whole.
    public private(set) var pictures: [PictureKey: PlatformPicture] = [:]
    /// Why the last pairing did not work, for the scan screen.
    public private(set) var notice: String?
    public private(set) var pairing = false

    private let keep = Keep()
    private var link: Link?
    private var listening: Task<Void, Never>?
    private var watching: (session: String, columns: Int, lines: Int)?
    /// Where each file on its way is being written.
    private var arriving: [String: (handle: FileHandle, url: URL)] = [:]
    /// The first row of each window of rows asked for, by sheet.
    private var rowsAsked: [SheetKey: Set<Int>] = [:]
    /// The bytes so far of each picture on its way.
    private var arrivingPictures: [PictureKey: Data] = [:]
    /// The last key sent, which the next one waits for.
    private var sending: Task<Void, Never>?
    /// What an ask is waiting to type into the terminal it asked for, and what was asked.
    private var asking: (command: String, prompt: String)?
    /// The files whose first words are on their way, to the note they are for.
    private var peeking: [String: UUID] = [:]
    /// The bytes of a file read for its first words.
    private static let peekBytes = 4096
    /// Each listed folder's parent and name, by its id, to say where a folder is from the top.
    private var parents: [String: (folder: String?, name: String)] = [:]
    /// How many times each folder has been listed, for a wait on the next.
    private var listings: [String: Int] = [:]
    /// What each session was last seen doing, so a change is told once.
    private var lastActivity: [String: Activity] = [:]
    /// The most notes kept.
    private static let notesKept = 200

    public init() {
        computer = keep.computer
        followed = keep.followed
        notes = keep.notes
        agent = keep.agent
    }

    // MARK: Pairing and connecting

    /// Pairs with the computer a scanned or opened pairing link names. A computer paired before
    /// is forgotten first: a new code is the person choosing this one.
    public func pair(link text: String) async {
        guard !pairing, let invite = Invite(link: text) else { return }
        pairing = true
        if computer != nil { await forget() }
        notice = nil
        await connect(to: Computer(invite: invite), code: invite.code)
        pairing = false
    }

    /// Connects when the app comes to the front.
    public func wake() async {
        guard let computer, link == nil else { return }
        await connect(to: computer, code: nil)
    }

    /// Lets the link go when the app leaves the front, so the computer's terminal takes its own
    /// size back.
    public func rest() async {
        await drop()
        if computer != nil { state = .connecting }
    }

    public func forget() async {
        await drop()
        keep.forget()
        computer = nil
        followed = []
        notes = []
        parents = [:]
        lastActivity = [:]
        sessions = []
        folders = [:]
        fetches.keys.forEach(discard)
        tabled = [:]
        rows = [:]
        rowsAsked = [:]
        paged = [:]
        marks = [:]
        pictures = [:]
        arrivingPictures = [:]
        watching = nil
        screen = nil
    }

    private func drop() async {
        listening?.cancel()
        listening = nil
        let old = link
        link = nil
        await old?.close()
    }

    private func connect(to computer: Computer, code: String?) async {
        await drop()
        state = .connecting
        let secret = keep.secret()
        let name = Phone.deviceName
        do {
            let (link, host) = try await within(seconds: 15) {
                let link = try await Link(secret: secret, computer: computer)
                return (link, try await link.greet(code: code, deviceName: name))
            }
            var known = computer
            if !host.isEmpty { known.name = host }
            keep.computer = known
            self.computer = known
            self.link = link
            state = .connected
            listening = Task { await self.listen(to: link) }
            if let watching {
                try? await link.ask(
                    .watch(session: watching.session, columns: watching.columns, lines: watching.lines))
            }
            resumeFetches()
            Task { await self.checkFollowed() }
        } catch LinkError.refused {
            await turnedAway(pairing: code != nil)
        } catch {
            if code != nil { notice = "Couldn't reach the computer. Try the code again." }
            state = .unreachable
        }
    }

    /// The computer refused: the code is spent, or it has forgotten this device.
    private func turnedAway(pairing: Bool) async {
        await forget()
        notice =
            pairing
            ? "That code no longer works. Choose Connect Device… again for a new one."
            : "The computer no longer knows this phone. Pair again."
    }

    private func listen(to link: Link) async {
        while !Task.isCancelled, let tell = try? await link.next() {
            take(tell)
        }
        guard !Task.isCancelled, self.link === link, let computer else { return }
        // The link ended on its own: try once more before saying so.
        self.link = nil
        await connect(to: computer, code: nil)
    }

    private func take(_ tell: Tell) {
        switch tell {
        case .sessions(let running):
            sessions = running
            noteChanges(in: running)
        case .screen(let session, let shown) where session == watching?.session: screen = shown
        case .gone(let session) where session == watching?.session: gone = true
        case .started(let session):
            if let ask = asking {
                asking = nil
                let running = sessions.first { $0.id == session }
                lastActivity[session] = .working
                note(
                    .session(
                        id: session, name: running.map(Phone.title) ?? "Terminal",
                        activity: .working, doing: ask.prompt))
                say(ask.command, to: session)
            } else {
                started = session
            }
        case .folder(let folder, let name, let items):
            folders[folder ?? Phone.top] = .listed(name: name, items: items)
            for item in items where item.isFolder { parents[item.id] = (folder, item.name) }
            listings[folder ?? Phone.top, default: 0] += 1
        case .noFolder(let folder):
            folders[folder ?? Phone.top] = .gone
            listings[folder ?? Phone.top, default: 0] += 1
        case .bytes(let file, let picture?, let from, let size, let data):
            arrived(picture: PictureKey(file: file, picture: picture), from: from, size: size, data)
        case .bytes(let file, nil, _, _, let data) where peeking[file] != nil && arriving[file] == nil:
            peeked(file, data)
        case .bytes(let file, nil, let from, let size, let data):
            arrived(file: file, from: from, size: size, data)
        case .noFile(let file, let picture?):
            arrivingPictures[PictureKey(file: file, picture: picture)] = nil
        case .noFile(let file, nil): failed(file)
        case .pages(let file, let width, let height, let count):
            paged[file] = .pages(width: width, height: height, count: count)
        case .marks(let file, let page, _, let drawn):
            marks[PageKey(file: file, page: page)] = drawn
        case .noPages(let file): paged[file] = .notPaged
        case .table(let file, let sheets): tabled[file] = .sheets(sheets)
        case .rows(let file, let sheet, let from, let came):
            let key = SheetKey(file: file, sheet: sheet)
            for (offset, row) in came.enumerated() { rows[key, default: [:]][from + offset] = row }
        case .noTable(let file): tabled[file] = .notTable
        default: break
        }
    }

    // MARK: One session

    /// Asks the computer for a new terminal. `started` names it when it runs.
    public func start() async {
        try? await link?.ask(.start())
    }

    /// The started session is open on screen.
    public func openedStarted() {
        started = nil
    }

    /// Starts the agent on `prompt` in a new terminal in `folder`, or at the top of the drive
    /// for `nil`. The inbox gains the session when it runs.
    public func ask(_ prompt: String, in folder: Item?) async {
        asking = (agent + " " + Phone.quoted(prompt), prompt)
        try? await link?.ask(.start(folder: folder?.id))
    }

    /// What a session's row is called: its folder, or its own name at the top of the drive.
    static func title(of session: Session) -> String {
        let folder = session.folder.split(separator: "/").last.map(String.init) ?? ""
        return folder.isEmpty ? session.name : folder
    }

    /// `text` as one word of a shell command, whatever it holds.
    static func quoted(_ text: String) -> String {
        "'" + text.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }

    /// Sends the watched session a message: the text, then Enter.
    public func say(_ message: String) {
        guard let session = watching?.session else { return }
        say(message, to: session)
    }

    /// Types `text` into `session` as a paste, then presses Enter once the paste has landed.
    private func say(_ text: String, to session: String) {
        send(.type(session: session, text: text))
        let before = sending
        sending = Task { [link] in
            await before?.value
            try? await Task.sleep(for: .milliseconds(150))
            try? await link?.ask(.press(session: session, key: .enter))
        }
    }

    public func watch(session: String, columns: Int, lines: Int) async {
        if watching?.session != session {
            screen = nil
            gone = false
        }
        watching = (session, columns, lines)
        try? await link?.ask(.watch(session: session, columns: columns, lines: lines))
    }

    public func leave() async {
        watching = nil
        screen = nil
        gone = false
        try? await link?.ask(.leave)
    }

    /// Types `text` into the watched session and presses Enter.
    /// Moves the watched terminal through its earlier output, towards older output when
    /// `lines` is positive.
    public func scroll(lines: Int) async {
        guard let session = watching?.session, lines != 0 else { return }
        try? await link?.ask(.scroll(session: session, lines: lines))
    }

    public func press(_ key: PressedKey) async {
        guard let session = watching?.session else { return }
        try? await link?.ask(.press(session: session, key: key))
    }

    /// Types what the keyboard gave into the watched terminal, in the order it was typed.
    public func typed(_ text: String) {
        guard let session = watching?.session else { return }
        send(text == "\n" ? .press(session: session, key: .enter) : .keys(session: session, text: text))
    }

    /// Erases the character before the cursor in the watched terminal.
    public func erased() {
        guard let session = watching?.session else { return }
        send(.press(session: session, key: .backspace))
    }

    /// Sends `ask` after everything sent before it: keys must arrive in the order typed.
    private func send(_ ask: Ask) {
        let before = sending
        sending = Task { [link] in
            await before?.value
            try? await link?.ask(ask)
        }
    }

    // MARK: The inbox

    /// Adds a row. A session has one row: a new one takes the old one's place, and keeps what
    /// was asked of it when the session says nothing of what it is doing.
    @discardableResult
    private func note(_ what: Note.What) -> UUID {
        var what = what
        if case .session(let id, let name, let activity, let doing) = what,
            let old = notes.firstIndex(where: { $0.session == id })
        {
            if doing.isEmpty, case .session(_, _, _, let before) = notes[old].what {
                what = .session(id: id, name: name, activity: activity, doing: before)
            }
            notes.remove(at: old)
        }
        let note = Note(what: what)
        notes.append(note)
        if notes.count > Phone.notesKept { notes.removeFirst(notes.count - Phone.notesKept) }
        keep.notes = notes
        return note.id
    }

    /// The person opened a row.
    public func read(_ note: UUID) {
        guard let index = notes.firstIndex(where: { $0.id == note }), !notes[index].read else { return }
        notes[index].read = true
        keep.notes = notes
    }

    /// The person cleared a row.
    public func clear(_ note: UUID) {
        notes.removeAll { $0.id == note }
        keep.notes = notes
    }

    /// A file's first bytes came: its first words go on its row.
    private func peeked(_ file: String, _ data: Data) {
        guard let note = peeking.removeValue(forKey: file),
            let index = notes.firstIndex(where: { $0.id == note })
        else { return }
        notes[index].preview = Phone.firstWords(of: String(decoding: data, as: UTF8.self))
        keep.notes = notes
    }

    /// The first words of a page or a web page's text: what it stresses first when it stresses
    /// anything, with no tags or marks.
    static func firstWords(of text: String) -> String {
        var text = text
        for cut in ["<style[^>]*>[\\s\\S]*?</style>", "<script[^>]*>[\\s\\S]*?</script>", "<head[^>]*>[\\s\\S]*?</head>"] {
            text = text.replacingOccurrences(of: cut, with: " ", options: [.regularExpression, .caseInsensitive])
        }
        if let stressed = text.range(of: "<strong>[\\s\\S]*?</strong>", options: .regularExpression) {
            text = String(text[stressed])
        }
        text = text.replacingOccurrences(of: "<[^>]*>", with: " ", options: .regularExpression)
        for (entity, plain) in ["&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": "\"", "&#39;": "'", "&nbsp;": " "] {
            text = text.replacingOccurrences(of: entity, with: plain)
        }
        text = text.replacingOccurrences(of: "[#*_`>]+", with: "", options: .regularExpression)
        text = text.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
        return String(text.trimmingCharacters(in: .whitespaces).prefix(200))
    }

    public func clearNotes() {
        notes = []
        keep.notes = notes
    }

    /// Tells of each session that has come to need the person or finished since it was last seen.
    private func noteChanges(in running: [Session]) {
        for session in running {
            let before = lastActivity[session.id] ?? lastNoted(session.id)
            lastActivity[session.id] = session.activity
            guard session.activity != before,
                session.activity == .needsYou || session.activity == .finished
            else { continue }
            note(
                .session(
                    id: session.id, name: Phone.title(of: session), activity: session.activity,
                    doing: session.doing))
        }
        lastActivity = lastActivity.filter { known in running.contains { $0.id == known.key } }
    }

    /// What the inbox last told of a session, when this run has not seen it yet.
    private func lastNoted(_ session: String) -> Activity? {
        for note in notes.reversed() {
            if case .session(let id, _, let activity, _) = note.what, id == session { return activity }
        }
        return nil
    }

    // MARK: Followed folders

    /// The names that lead to `folder` from the top of the drive, once the folders above it
    /// have been listed.
    private func path(of folder: String) -> [String]? {
        var names: [String] = []
        var next: String? = folder
        while let id = next {
            guard let above = parents[id] else { return nil }
            names.insert(above.name, at: 0)
            next = above.folder
        }
        return names
    }

    public func follows(_ folder: String) -> Bool {
        guard let path = path(of: folder) else { return false }
        return followed.contains { $0.path == path }
    }

    /// Follows `folder`, or stops following it.
    public func toggleFollow(_ folder: String) {
        guard let path = path(of: folder) else { return }
        if let index = followed.firstIndex(where: { $0.path == path }) {
            var told = keep.told
            told[followed[index].id] = nil
            keep.told = told
            followed.remove(at: index)
        } else {
            followed.append(Followed(path: path))
            Task { await checkFollowed() }
        }
        keep.followed = followed
    }

    /// Lists `folder` and waits for the answer, for a few seconds.
    private func listed(_ folder: String?) async -> Folder? {
        let key = folder ?? Phone.top
        let before = listings[key, default: 0]
        try? await link?.ask(.list(folder: folder))
        for _ in 0..<50 where listings[key, default: 0] == before {
            try? await Task.sleep(for: .milliseconds(100))
        }
        return listings[key, default: 0] == before ? nil : folders[key]
    }

    /// The items of the folder `path` names from the top, listed now.
    private func items(at path: [String]) async -> [Item]? {
        var folder: String?
        for name in path {
            guard case .listed(_, let items) = await listed(folder),
                let next = items.first(where: { $0.isFolder && $0.name == name })
            else { return nil }
            folder = next.id
        }
        if case .listed(_, let items) = await listed(folder) { return items }
        return nil
    }

    /// Tells of the files that are new in each followed folder. The first look at a folder
    /// tells only of its last file by name, the newest of files named by their date.
    public func checkFollowed() async {
        for followed in followed {
            guard let items = await items(at: followed.path) else { continue }
            let files = items.filter { !$0.isFolder && $0.kind != "terminal" }
            var told = keep.told
            let fresh: [Item]
            if let before = told[followed.id] {
                fresh = files.filter { !before.contains($0.name) }
            } else {
                fresh = files.max { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
                    .map { [$0] } ?? []
            }
            told[followed.id] = files.map(\.name)
            keep.told = told
            for file in fresh {
                let row = note(.file(name: file.name, kind: file.kind, folder: followed.path))
                // Only text has first words to show.
                let words = ["html", "htm", "md", "txt"].contains(file.fileExtension ?? "")
                if words || file.kind == "page" {
                    peeking[file.id] = row
                    send(.read(file: file.id, from: 0, length: Phone.peekBytes))
                }
            }
        }
    }

    /// The file a note tells of, as the computer lists it now.
    public func file(named name: String, in path: [String]) async -> Item? {
        await items(at: path)?.first { !$0.isFolder && $0.name == name }
    }

    // MARK: Files

    /// Asks for what is in `folder`, or at the top of the drive for `nil`. `folders` gains it.
    public func list(folder: String?) async {
        try? await link?.ask(.list(folder: folder))
    }

    /// Brings `item`'s file to this device a piece at a time. `fetches` follows it.
    public func fetch(_ item: Item) {
        discard(item.id)
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("northroom-files").appendingPathComponent(UUID().uuidString)
        let url = folder.appendingPathComponent(item.fileName)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: url.path, contents: nil)
        guard let handle = try? FileHandle(forWritingTo: url) else {
            fetches[item.id] = .failed
            return
        }
        arriving[item.id] = (handle, url)
        fetches[item.id] = .fetching(received: 0, size: item.size ?? 0)
        send(.read(file: item.id, from: 0, length: Phone.pieceBytes))
    }

    /// Lets go of the file `id` and this device's copy of it.
    public func discard(_ id: String) {
        try? arriving.removeValue(forKey: id)?.handle.close()
        if case .ready(let url) = fetches.removeValue(forKey: id) {
            try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
        }
    }

    /// A piece of `file` came. The next is asked for, or the file is whole.
    private func arrived(file: String, from: Int, size: Int, _ data: Data) {
        guard let landing = arriving[file], case .fetching(let received, _) = fetches[file],
            from == received
        else { return }
        try? landing.handle.write(contentsOf: data)
        let now = received + data.count
        if data.isEmpty || now >= size {
            try? landing.handle.close()
            arriving[file] = nil
            fetches[file] = .ready(landing.url)
        } else {
            fetches[file] = .fetching(received: now, size: size)
            send(.read(file: file, from: now, length: Phone.pieceBytes))
        }
    }

    private func failed(_ file: String) {
        try? arriving.removeValue(forKey: file)?.handle.close()
        fetches[file] = .failed
    }

    // MARK: Tables

    /// Asks whether `file` is shown as a table. `tabled` gains the answer.
    public func askTable(of file: String) {
        send(.table(file: file))
    }

    /// Asks for the window of rows that holds `row`, unless it was asked for.
    public func askRows(around row: Int, sheet: Int, of file: String) {
        let key = SheetKey(file: file, sheet: sheet)
        let from = row / Phone.rowsAsked * Phone.rowsAsked
        guard rowsAsked[key, default: []].insert(from).inserted else { return }
        send(.rows(file: file, sheet: sheet, from: from, count: Phone.rowsAsked))
    }

    /// Lets go of everything known of `file`'s tables.
    public func discardTable(of file: String) {
        tabled[file] = nil
        rows = rows.filter { $0.key.file != file }
        rowsAsked = rowsAsked.filter { $0.key.file != file }
    }

    // MARK: Pages

    /// Asks whether `file` is shown as pages. `paged` gains the answer.
    public func askPages(of file: String) {
        send(.pages(file: file))
    }

    /// Asks what page `page` of `file` draws `width` points wide, unless it is known.
    public func askPage(_ page: Int, of file: String, width: Double) {
        guard marks[PageKey(file: file, page: page)] == nil else { return }
        send(.page(file: file, page: page, width: width))
    }

    /// Asks for a picture on `file`'s pages, unless it is here or on its way.
    public func askPicture(_ picture: Int, of file: String) {
        let key = PictureKey(file: file, picture: picture)
        guard pictures[key] == nil, arrivingPictures[key] == nil else { return }
        arrivingPictures[key] = Data()
        send(.read(file: file, picture: picture, from: 0, length: Phone.pieceBytes))
    }

    /// Lets go of a page that left the screen and the pictures only it shows.
    public func discardPage(_ page: Int, of file: String) {
        guard let drawn = marks.removeValue(forKey: PageKey(file: file, page: page)) else { return }
        let stillShown = Set(
            marks.filter { $0.key.file == file }.values.joined().compactMap(\.picture))
        for picture in drawn.compactMap(\.picture) where !stillShown.contains(picture) {
            let key = PictureKey(file: file, picture: picture)
            pictures[key] = nil
            arrivingPictures[key] = nil
        }
    }

    /// Lets go of everything known of `file`'s pages.
    public func discardPages(of file: String) {
        paged[file] = nil
        marks = marks.filter { $0.key.file != file }
        pictures = pictures.filter { $0.key.file != file }
        arrivingPictures = arrivingPictures.filter { $0.key.file != file }
    }

    /// A piece of a picture came. The next is asked for, or the picture is whole.
    private func arrived(picture key: PictureKey, from: Int, size: Int, _ data: Data) {
        guard var bytes = arrivingPictures[key], from == bytes.count else { return }
        bytes.append(data)
        if data.isEmpty || bytes.count >= size {
            arrivingPictures[key] = nil
            pictures[key] = PlatformPicture(data: bytes)
        } else {
            arrivingPictures[key] = bytes
            send(
                .read(
                    file: key.file, picture: key.picture, from: bytes.count,
                    length: Phone.pieceBytes))
        }
    }

    /// Asks again for the next piece of each file that was on its way when the link ended.
    private func resumeFetches() {
        for (file, fetch) in fetches {
            if case .fetching(let received, _) = fetch {
                send(.read(file: file, from: received, length: Phone.pieceBytes))
            }
        }
        for (key, bytes) in arrivingPictures {
            send(
                .read(
                    file: key.file, picture: key.picture, from: bytes.count,
                    length: Phone.pieceBytes))
        }
    }

    private static var deviceName: String {
        #if canImport(UIKit)
            UIDevice.current.name
        #else
            Host.current().localizedName ?? "Device"
        #endif
    }
}

/// `work`'s result, or `LinkError.closed` when it takes longer than `seconds`.
private func within<T: Sendable>(
    seconds: Double, _ work: @escaping @Sendable () async throws -> T
) async throws -> T {
    try await withThrowingTaskGroup(of: T.self) { group in
        group.addTask(operation: work)
        group.addTask {
            try await Task.sleep(for: .seconds(seconds))
            throw LinkError.closed
        }
        defer { group.cancelAll() }
        guard let first = try await group.next() else { throw LinkError.closed }
        return first
    }
}
