import Foundation
import Observation
import PhoneLink
import PhoneNotice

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

    /// How an HTML file runs here, once the computer has said: as a live page whose requests it
    /// answers, or not, by a computer from before live pages or for a file that is no HTML file
    /// of its drive.
    public enum Lived: Equatable {
        /// Asked for, and not answered yet.
        case opening
        case running(LivePage)
        case refused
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
    static let pieceBytes = 1024 * 1024

    /// The key `folders` keeps the top of the drive under.
    public static let top = ""

    /// The computer this device is paired with. `nil` shows the scan screen.
    public private(set) var computer: Computer?
    public internal(set) var state = State.connecting
    public private(set) var sessions: [Session] = []
    /// The computer's skin for the phone's light and dark looks, once it has said (`Skin`).
    public private(set) var looks: (light: Look, dark: Look)?
    /// The watched terminal's screen, once the computer has sent it.
    public private(set) var screen: Screen?
    /// Set when the watched session ended.
    public private(set) var gone = false
    /// The session this device just started, for the sessions screen to open, once.
    public private(set) var started: String?
    /// The inbox, in the order its rows came: a row a session, a row a new file.
    public private(set) var notes: [Note] = []
    /// The chats with the agent, in the order they were started.
    public private(set) var chats: [Chat] = []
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
    /// How each HTML file open here runs, by id.
    public private(set) var lived: [String: Lived] = [:]
    /// The pages pinned to the computer's Home, once it has said (`Home`).
    public internal(set) var home: [PinnedPage]?
    /// The tabs of this phone's bar.
    var bar: Bar {
        didSet { keep.bar = bar }
    }
    /// The file that says what the bar holds.
    var tabsFollowed = TabsFollowed()
    /// How tall what each of them holds is, by its path, once it was drawn here.
    var holds: [String: CGFloat] = [:]
    /// Those of them that run here, the one that came into sight longest ago first.
    @ObservationIgnored var widgetsRun: [String] = []
    /// The web view of each live page, by the page's name on the computer: it takes the page's
    /// answers and changes.
    @ObservationIgnored private var liveViews: [String: LiveViewHold] = [:]
    /// Which files are shown as tables, by id.
    public private(set) var tabled: [String: Tabled] = [:]
    /// The rows that have come of each sheet, by their number.
    public private(set) var rows: [SheetKey: [Int: [TableCell?]]] = [:]
    /// Which files are shown as pages, by id.
    public private(set) var paged: [String: Paged] = [:]
    /// What each page asked for draws.
    public private(set) var marks: [PageKey: [Mark]] = [:]
    /// The pictures on pages that have come whole.
    public internal(set) var pictures: [PictureKey: PlatformPicture] = [:]
    /// Why the last pairing did not work, for the scan screen.
    public internal(set) var notice: String?
    public private(set) var pairing = false
    /// The messages the computer takes beyond the first set (`welcome`'s `can`).
    public internal(set) var can: Set<String> = []
    /// What has come of each session's history, by session.
    public private(set) var conversations: [String: Conversation] = [:]
    /// The sessions the computer said have no history to read: their terminals show.
    public private(set) var unread: Set<String> = []
    /// The parts of a history one ask is for.
    private static let historyParts = 40
    /// What is being typed over now: a cell, a run, a field or what a file holds.
    public internal(set) var typing: Typing?
    /// The fields of a PDF's form on each page that is on screen.
    public internal(set) var fields: [PageKey: [FormField]] = [:]
    /// The text each open file holds though it is not text, once the computer has said.
    public internal(set) var held: [String: HeldText] = [:]
    /// The changes each file took here, oldest first, to take back one after another.
    public internal(set) var madeHere: [String: [Made]] = [:]
    /// The changes taken back in each file, the last taken back last, to make again.
    public internal(set) var takenBack: [String: [Made]] = [:]
    /// How the last save of each text file typed in here went.
    public internal(set) var saves: [String: Save] = [:]
    /// The change each file was asked to take and has not answered, and which way.
    var pending: [String: (made: Made, way: Way)] = [:]
    /// Each file as the computer last said it is, for the next write.
    var stamps: [String: Stamp] = [:]
    /// The text typed in each file while an earlier save of it is on its way.
    var unsaved: [String: Data] = [:]
    /// The text of each file that is on its way to the computer.
    var saving: [String: Data] = [:]
    /// The width each page on screen was asked for, to ask again after a change.
    var pageWidths: [PageKey: Double] = [:]
    /// The item each fetched file is, to fetch it again after a change.
    var fetched: [String: Item] = [:]
    /// The files open here that are text with a view of their own, which show as their source
    /// too, and how each was when the computer said so.
    public internal(set) var sources: [String: Stamp] = [:]
    /// The pages (Markdown) typed in as they are laid out, by file.
    public internal(set) var typedPages: [String: PageModel] = [:]
    /// Each source file open here in its colours, once the computer has said (`Colours`).
    public internal(set) var colouredFiles: [String: ColouredFile] = [:]
    /// What each chart on screen draws, at the size it was last asked for (`Charts`).
    public internal(set) var charts: [ChartKey: ChartDrawing] = [:]
    /// Whether each file open here is a 3D model, and its still (`Model`).
    public internal(set) var modelled: [String: Modelled] = [:]
    /// How many times each model's still was asked for while it was being drawn.
    var modelTries: [String: Int] = [:]
    /// Each model open here made ready to draw, as far as it has come (`ModelTurn`).
    public internal(set) var scenes: [String: SceneLoad] = [:]
    /// The pieces of each model made ready to draw that have come.
    @ObservationIgnored var sceneBytes: [String: Data] = [:]
    /// The wait for typing to pause in each page, after which what was typed goes.
    @ObservationIgnored var pagePauses: [String: Task<Void, Never>] = [:]

    private let keep = Keep()
    private var link: Link?
    /// Counts the connections begun. One that ends after a newer was begun changes nothing: an
    /// old one failing must not say the computer can't be reached while the new one holds.
    private var attempt = 0
    private var listening: Task<Void, Never>?
    private var watching: (session: String, columns: Int, lines: Int)?
    /// Where each file on its way is being written.
    private var arriving: [String: (handle: FileHandle, url: URL)] = [:]
    /// The first row of each window of rows asked for, by sheet.
    var rowsAsked: [SheetKey: Set<Int>] = [:]
    /// The bytes so far of each picture on its way.
    var arrivingPictures: [PictureKey: Data] = [:]
    /// The last key sent, which the next one waits for.
    private var sending: Task<Void, Never>?
    /// What an ask is waiting to type into the terminal it asked for, and what was asked.
    /// `chat` is set when the terminal is only there to carry one turn of a chat.
    private struct Launch {
        let id = UUID()
        var command: String?
        var prompt = ""
        var chat: UUID?
    }

    private var asking: Launch?
    var starting: Bool { asking != nil }
    /// The terminals that carry a chat's turn: no row tells of them.
    private var carrying: Set<String> = []
    /// The files being read whole for their text, and the text of those that came.
    private var reading: Set<String> = []
    private var texts: [String: Data] = [:]
    /// The folder at the top of the drive that chats are kept in, as pages.
    public static let chatsFolder = "Chats"
    /// The files whose first words are on their way, to the note they are for.
    private var peeking: [String: UUID] = [:]
    /// The bytes of a file read for its first words.
    private static let peekBytes = 4096
    /// Each listed folder's parent and name, by its id, to say where a folder is from the top.
    var readingPlaces: [String: Int] = [:]
    private var filePaths: [String: String] = [:]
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
        bar = keep.bar
        notes = keep.notes
        agent = keep.agent
        // A turn that was waiting when the app last closed has no one waiting for it now.
        chats = keep.chats.map { chat in
            var chat = chat
            if chat.waiting {
                chat.turns[chat.turns.count - 1].answer = Phone.noAnswer
                chat.turns[chat.turns.count - 1].failed = true
            }
            return chat
        }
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
        // The computer stops sending notices to a phone that has left it.
        if can.contains("notify"), let link {
            try? await link.ask(.notify(token: nil, sandbox: false, key: nil))
            // Time for it to leave before the link closes.
            try? await Task.sleep(for: .milliseconds(300))
        }
        NoticeKey.forget()
        await drop()
        pagePauses.values.forEach { $0.cancel() }
        pagePauses = [:]
        typedPages = [:]
        keep.forget()
        computer = nil
        followed = []
        notes = []
        chats = []
        carrying = []
        readingPlaces = [:]
        filePaths = [:]
        parents = [:]
        lastActivity = [:]
        sessions = []
        home = nil
        bar = Bar()
        tabsFollowed = TabsFollowed()
        widgetsRun = []
        holds = [:]
        lived = [:]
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
        conversations = [:]
        unread = []
        // The next computer says its own skin, or the phone keeps the system's colours.
        looks = nil
    }

    private func drop() async {
        cancelLaunch()
        let waiting = receipts
        receipts.removeAll()
        for reply in waiting.values { reply.finish(nil) }
        // No answer comes on another link for what a live page asked on this one.
        for hold in liveViews.values { hold.view?.linkEnded() }
        listening?.cancel()
        listening = nil
        let old = link
        link = nil
        await old?.close()
    }

    private func connect(to computer: Computer, code: String?) async {
        attempt += 1
        let mine = attempt
        await drop()
        state = .connecting
        let secret = keep.secret()
        let name = Phone.deviceName
        do {
            let (link, host) = try await within(seconds: 15) {
                let link = try await Link(secret: secret, computer: computer)
                return (link, try await link.greet(code: code, deviceName: name))
            }
            // A newer connection was begun while this one was made: it is let go.
            guard mine == attempt else {
                await link.close()
                return
            }
            var known = computer
            if !host.isEmpty { known.name = host }
            keep.computer = known
            self.computer = known
            self.link = link
            can = await link.can
            state = .connected
            listening = Task { await self.listen(to: link) }
            if let watching {
                try? await link.ask(
                    .watch(session: watching.session, columns: watching.columns, lines: watching.lines))
            }
            resumeFetches()
            resumeLive()
            resumeChanges()
            resumeTypedPages()
            // The top of the drive, where the file of the tabs is (`TabsFile`). This also has the
            // computer say how Home is.
            tabsFollowed.parts = ""
            if showsHome { send(.folders([""])) }
            Task { await self.checkFollowed() }
            Notices.shared.phone = self
            await tellNotices()
            Task { await Notices.shared.ask() }
        } catch LinkError.refused {
            if mine == attempt { await turnedAway(pairing: code != nil) }
        } catch {
            guard mine == attempt else { return }
            if code != nil { notice = "Couldn't reach the computer. Try the code again." }
            state = .unreachable
        }
    }

    /// Tells the computer where this phone takes notices, once Apple gave its address and if
    /// the computer sends any.
    func tellNotices() async {
        guard can.contains("notify"), let token = Notices.shared.token,
            let key = NoticeKey.made()
        else { return }
        let hex = key.map { String(format: "%02x", $0) }.joined()
        try? await link?.ask(.notify(token: token, sandbox: Notices.sandbox, key: hex))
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
            guard !Task.isCancelled, self.link === link else { return }
            take(tell)
        }
        guard !Task.isCancelled, self.link === link, let computer else { return }
        // The link ended on its own: try once more before saying so.
        self.link = nil
        await connect(to: computer, code: nil)
    }

    func take(_ tell: Tell) {
        switch tell {
        case .receipt(let token, let ok, let value):
            receipts.removeValue(forKey: token)?.finish(ok ? (value ?? "") : nil)
        case .sessions(let running):
            sessions = running
            noteChanges(in: running)
        case .look(let light, let dark): looks = (light, dark)
        case .screen(let session, let shown) where session == watching?.session: screen = shown
        case .gone(let session) where session == watching?.session: gone = true
        case .started(let session):
            guard let ask = asking else { return }
            asking = nil
            if let command = ask.command {
                if let id = ask.chat {
                    guard chats.contains(where: { $0.id == id }) else { return }
                    carrying.insert(session)
                    say(command, to: session)
                    return
                }
                let running = sessions.first { $0.id == session }
                lastActivity[session] = .working
                note(
                    .session(
                        id: session, name: running.map(Phone.title) ?? "Terminal",
                        activity: .working, doing: ask.prompt))
                say(command, to: session)
            } else {
                started = session
            }
        case .folder(let folder, let name, let items):
            folders[folder ?? Phone.top] = .listed(name: name, items: items)
            for item in items where item.isFolder { parents[item.id] = (folder, item.name) }
            let prefix = folder.flatMap { path(of: $0) } ?? []
            for item in items where !item.isFolder {
                filePaths[item.id] = (prefix + [item.fileName]).joined(separator: "/")
            }
            listings[folder ?? Phone.top, default: 0] += 1
        case .noFolder(let folder):
            folders[folder ?? Phone.top] = .gone
            listings[folder ?? Phone.top, default: 0] += 1
        case .bytes(let file, let picture?, let from, let size, let data):
            arrived(picture: PictureKey(file: file, picture: picture), from: from, size: size, data)
        case .bytes(let file, nil, _, _, let data) where file == tabsFollowed.file: tookTabs(data)
        case .bytes(let file, nil, _, _, let data) where reading.remove(file) != nil:
            texts[file] = data
        case .noFile(let file, nil) where reading.remove(file) != nil:
            texts[file] = Data()
        case .bytes(let file, nil, _, _, let data) where peeking[file] != nil && arriving[file] == nil:
            peeked(file, data)
        case .bytes(let file, nil, let from, let size, let data):
            arrived(file: file, from: from, size: size, data)
        case .noFile(let file, let picture?):
            arrivingPictures[PictureKey(file: file, picture: picture)] = nil
        case .noFile(let file, nil) where saves[file] == .saving: notSaved(file)
        case .noFile(let file, nil): failed(file)
        case .pages(let file, let width, let height, let count):
            paged[file] = .pages(width: width, height: height, count: count)
        case .marks(let file, let page, _, let drawn, let filled):
            let key = PageKey(file: file, page: page)
            guard pageWidths[key] != nil else { return }
            marks[key] = drawn
            fields[key] = filled
            for picture in drawn.compactMap(\.picture) { askPicture(picture, of: file) }
        case .noPages(let file): paged[file] = .notPaged
        case .table(let file, let sheets): tabled[file] = .sheets(sheets)
        case .rows(let file, let sheet, let from, let came):
            let key = SheetKey(file: file, sheet: sheet)
            for (offset, row) in came.enumerated() { rows[key, default: [:]][from + offset] = row }
        case .noTable(let file): tabled[file] = .notTable
        case .history(let session, let conversation, let from, let total, let parts):
            if let index = notes.firstIndex(where: { $0.session == session }),
                let said = parts.last(where: { $0.part == "said" })?.text,
                from + parts.count == total, sessions.first(where: { $0.id == session })?.activity == .finished {
                let preview = Phone.firstWords(of: String(said.prefix(800)))
                if notes[index].preview != preview { notes[index].preview = preview; keep.notes = notes }
            }
            unread.remove(session)
            if var known = conversations[session], known.conversation == conversation {
                known.take(conversation: conversation, from: from, total: total, parts: parts)
                conversations[session] = known
            } else if conversations[session] != nil {
                // The session is in another conversation now: its newest parts are asked for.
                conversations[session] = nil
                send(.history(session: session, count: Phone.historyParts, grounds: saidGrounds))
            } else {
                conversations[session] = Conversation(
                    conversation: conversation, from: from, total: total, parts: parts)
            }
        case .noHistory(let session):
            conversations[session] = nil
            unread.insert(session)
        case .home(let widgets): tookHome(widgets)
        case .listing("", let top, let part, let more): tookListing(at: top, part, more: more)
        case .live(let file, let page): tookLive(page, of: file)
        case .noLive(let file) where lived[file] == .opening: lived[file] = .refused
        case .fetched(let live, let piece): liveViews[live]?.view?.take(piece)
        case .liveChanged(let live, let reload): liveViews[live]?.view?.changed(reload: reload)
        case .blocks(let file, let page): tookBlocks(page, of: file)
        case .noBlocks(let file): refusedBlocks(file)
        case .source(let file, let stamp):
            sources[file] = stamp
            stamps[file] = stamp
        case .noSource(let file): sources[file] = nil
        case .colours(let file, let units, let colours):
            colouredFiles[file] = .coloured(units: units, colours)
        case .noColours(let file): colouredFiles[file] = .plain
        case .chart(let file, let sheet, let chart, let width, let height, let marks):
            tookChart(
                ChartKey(file: file, sheet: sheet, chart: chart),
                ChartDrawing(width: width, height: height, marks: marks))
        case .noChart(let file, let sheet, let chart):
            tookChart(ChartKey(file: file, sheet: sheet, chart: chart), nil)
        case .model(let file, let still, let drawing):
            tookModel(file, still: still, drawing: drawing)
        case .noModel(let file): modelled[file] = .notModel
        case .scene(let file, let from, let size, let piece):
            tookScene(file, from: from, size: size, piece)
        case .noScene(let file): noScene(file)
        default: takeChange(tell)
        }
    }

    // MARK: What was said in a session

    /// Whether the computer says what was said in a session.
    public var readsHistory: Bool { can.contains("history") }

    /// Asks what was said in `session`: the newest parts, or with some here already, the last
    /// of them (it may have grown) and what came since.
    public func readHistory(of session: String) async {
        guard readsHistory else { return }
        if let known = conversations[session], !known.parts.isEmpty {
            try? await link?.ask(
                .history(
                    session: session, from: known.end - 1, count: Phone.historyParts,
                    grounds: saidGrounds))
        } else {
            try? await link?.ask(
                .history(session: session, count: Phone.historyParts, grounds: saidGrounds))
        }
    }

    /// Asks for the parts before the ones here.
    public func readEarlier(of session: String) async {
        guard let known = conversations[session], known.from > 0 else { return }
        try? await link?.ask(
            .history(
                session: session, before: known.from, count: Phone.historyParts,
                grounds: saidGrounds))
    }

    /// Asks again whether `session` has a history, as its screen opens: one with none when it
    /// was last asked may have one now.
    public func openHistory(of session: String) async {
        unread.remove(session)
        await readHistory(of: session)
    }

    /// Sends `session` a message: the text, then Enter. The history is read again soon after,
    /// when the message is in it.
    public func say(_ message: String, in session: String) {
        say(message, to: session)
        Task {
            try? await Task.sleep(for: .milliseconds(800))
            await readHistory(of: session)
        }
    }

    // MARK: One session

    /// Asks the computer for a new terminal. `started` names it when it runs.
    public func start() async {
        await launch(Launch())
    }

    private func cancelLaunch() {
        let pending = asking
        asking = nil
        if let id = pending?.chat, let chat = chats.first(where: { $0.id == id }), chat.waiting {
            answered(id, chat.turns.count, with: Phone.noAnswer, failed: true)
        }
    }

    /// Started replies carry no request ID. Only one request can be in flight,
    /// and a late reply must never receive the next request's command.
    private func launch(_ request: Launch, in folder: Item? = nil) async {
        guard let link, asking == nil else { return }
        asking = request
        Task { [weak self, id = request.id] in
            try? await Task.sleep(for: .seconds(20))
            await self?.launchFailed(id)
        }
        do {
            try await link.ask(.start(folder: folder?.id))
        } catch {
            await launchFailed(request.id)
        }
    }

    private func launchFailed(_ id: UUID) async {
        guard asking?.id == id else { return }
        cancelLaunch()
        if let computer { await connect(to: computer, code: nil) }
    }

    /// The started session is open on screen.
    public func openedStarted() {
        started = nil
    }

    /// Starts the agent on `prompt` in a new terminal in `folder`, or at the top of the drive
    /// for `nil`. The inbox gains the session when it runs.
    public func ask(_ prompt: String, in folder: Item?, using program: String? = nil) async {
        await launch(Launch(command: (program ?? agent) + " " + Phone.quoted(prompt.hasPrefix("-") ? " " + prompt : prompt), prompt: prompt), in: folder)
    }

    /// What a session's row is called: its folder, or its own name at the top of the drive.
    static func title(of session: Session) -> String {
        let folder = session.folder.components(separatedBy: " / ").last ?? ""
        let name = session.agent.isEmpty ? session.name : session.agent
        return folder.isEmpty || folder == name ? name : "\(name) · \(folder)"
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
        // Legacy hosts also use Return for approvals. A chat on a legacy
        // host cannot identify a bridge, so only send keystrokes to a terminal.
        if sessions.first(where: { $0.id == session })?.bridge != nil { return }
        let before = sending
        sending = Task { [link] in
            await before?.value
            try? await Task.sleep(for: .milliseconds(150))
            try? await link?.ask(.press(session: session, key: .enter))
        }
    }

    func begin(_ program: String, in folder: Item?) async throws -> String {
        let token = UUID().uuidString
        let ask = Ask.compose(token: token, program: program, folder: folder?.id)
        guard let id = await request(ask, token: token) else { throw DraftError.start }
        return id
    }

    /// A newly started program may take a few seconds to announce its log.
    /// Never send a delayed prompt to a shell or a different conversation.
    func deliver(_ text: String, files: [String], to session: String, expecting expected: String? = nil) async throws {
        guard let link else { throw DraftError.offline }
        for _ in 0..<200 {
            guard self.link === link, let running = sessions.first(where: { $0.id == session })
            else { throw DraftError.offline }
            if let bridge = running.bridge, !bridge.isEmpty {
                guard expected == nil || expected == bridge else { throw DraftError.changed }
                let token = UUID().uuidString
                let ask = Ask.message(token: token, session: session, bridge: bridge, text: text, files: files)
                guard await request(ask, token: token) != nil else { throw DraftError.changed }
                await readHistory(of: session)
                return
            }
            try await Task.sleep(for: .milliseconds(100))
        }
        throw DraftError.start
    }

    func upload(_ data: Data, name: String) async throws -> String {
        guard let link, can.contains("upload") else { throw DraftError.offline }
        var from = 0
        repeat {
            let end = min(from + Self.pieceBytes, data.count)
            let token = UUID().uuidString
            let ask = Ask.upload(token: token, name: name, from: from,
                data: data.subdata(in: from..<end), last: end == data.count)
            guard self.link === link, let value = await request(ask, token: token)
            else { throw DraftError.importFailed }
            if end == data.count {
                guard !value.isEmpty else { throw DraftError.importFailed }
                return value
            }
            from = end
        } while from < data.count
        throw DraftError.importFailed
    }

    func withReferences(_ text: String, files: [String]) async throws -> String {
        guard !files.isEmpty else { return text }
        guard let link else { throw DraftError.offline }
        _ = await listed(nil)
        guard self.link === link else { throw DraftError.offline }
        let paths = try files.map { id -> String in
            guard let path = filePaths[id], !path.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
            else { throw DraftError.importFailed }
            return path
        }
        return text + "\nFiles in the drive: " + paths.joined(separator: ", ")
    }

    private struct Receipt {
        let continuation: CheckedContinuation<String?, Never>
        let timer: Task<Void, Never>
        func finish(_ value: String?) {
            timer.cancel()
            continuation.resume(returning: value)
        }
    }
    @ObservationIgnored private var receipts: [String: Receipt] = [:]

    /// No operation is retried on another link. Timeout covers a computer
    /// that disconnects between receiving a request and sending the result.
    func request(_ ask: Ask, token: String) async -> String? {
        guard let link, receipts[token] == nil, !Task.isCancelled else { return nil }
        return await withCheckedContinuation { continuation in
            let timer = Task { [weak self] in
                do { try await Task.sleep(for: .seconds(20)) } catch { return }
                self?.receipts.removeValue(forKey: token)?.finish(nil)
            }
            receipts[token] = Receipt(continuation: continuation, timer: timer)
            Task { [weak self] in
                guard self?.link === link else { return }
                do { try await link.ask(ask) }
                catch { self?.receipts.removeValue(forKey: token)?.finish(nil) }
            }
        }
    }

    func decide(_ session: String, review: Review, allow: Bool) async -> Bool {
        guard can.contains("decide"), !allow || review.allow,
            sessions.first(where: { $0.id == session })?.review == review
        else { return false }
        let ask = Ask.decide(session: session, token: review.token, allow: allow)
        return await request(ask, token: review.token) != nil
    }

    /// Answers what `session`'s agent asks, while it still asks what `asked` shows, as a press
    /// on the computer would. A computer from before takes a grant for this once or a
    /// rejection alone.
    func answer(_ session: String, asked: Asked, with given: Asked.Given) async -> Bool {
        guard let running = sessions.first(where: { $0.id == session }), running.asking == asked
        else { return false }
        guard running.asked == nil, let review = running.review else {
            guard can.contains("answer") else { return false }
            let ask = Ask.answer(session: session, token: asked.token, given: given)
            return await request(ask, token: asked.token) != nil
        }
        guard case .choice(let at) = given, asked.choices?.indices.contains(at) == true else {
            return false
        }
        // The grant comes first where there is one; the rejection is always last.
        let allow = review.allow && at == 0
        return await decide(session, review: review, allow: allow)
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

    /// Why an ask was not sent.
    enum Unsent: Equatable {
        /// It is longer than one message carries (`LinkError.tooLong`), which is refused here
        /// rather than end the link.
        case tooLong
        /// There is no link, or it ended.
        case noLink
    }

    /// Sends `ask` after everything sent before it: keys must arrive in the order typed.
    /// `unsent` is told when it could not go.
    func send(_ ask: Ask, unsent: ((Unsent) -> Void)? = nil) {
        let before = sending
        sending = Task { [link] in
            await before?.value
            guard let link else {
                unsent?(.noLink)
                return
            }
            do {
                try await link.ask(ask)
            } catch LinkError.tooLong {
                unsent?(.tooLong)
            } catch {
                unsent?(.noLink)
            }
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
        chats.removeAll { !$0.waiting }
        keepChats()
        keep.notes = notes
    }

    /// Tells of each session that has come to need the person or finished since it was last seen.
    private func noteChanges(in running: [Session]) {
        carrying = carrying.filter { carried in running.contains { $0.id == carried } }
        for session in running where !carrying.contains(session.id) {
            let before = lastActivity[session.id] ?? lastNoted(session.id)
            lastActivity[session.id] = session.activity
            guard session.activity != before,
                session.activity == .needsYou || session.activity == .finished
            else { continue }
            if session.activity == .finished && readsHistory {
                // Its parts join the conversation's, so they come as the conversation asks.
                send(.history(session: session.id, count: 4, grounds: saidGrounds))
            }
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

    // MARK: Chats

    /// What a turn is answered with when no answer could be had.
    static let noAnswer = "No answer came. Northroom has to be open on the computer."

    /// What a turn is answered with when the agent wrote nothing: most often it is not there to
    /// run.
    static func nothingSaid(by agent: String) -> String {
        if agent == "codex" {
            return "No reply from Codex. Check that the drive is a Git repository and that `codex exec` works there."
        }
        let name = chatProgram(agent).map { "`\($0)`" } ?? "your agent"
        return "No reply. Check that \(name) runs in a terminal on the computer."
    }

    /// The sessions the person runs: every one but the terminals that carry a chat's turn.
    public var running: [Session] { sessions.filter { !carrying.contains($0.id) } }

    /// A chat with nothing asked yet, about the file at `about` when it is about one. It is
    /// kept once it has a turn.
    public func newChat(about: String? = nil) -> UUID {
        chats.removeAll { $0.turns.isEmpty }
        let chat = Chat(about: about)
        chats.append(chat)
        return chat.id
    }

    /// Asks the agent `text` as the next turn of a chat. A terminal at the top of the drive
    /// runs the agent once, with its answer written to the chat's page, and ends.
    public func chat(_ text: String, in id: UUID, using selected: String? = nil) async {
        let program = selected ?? agent
        guard let index = chats.firstIndex(where: { $0.id == id }), !chats[index].waiting else { return }
        let turn = chats[index].turns.count + 1
        if turn == 1 { chats[index].name = Phone.chatName(for: text, at: Date(), id: id) }
        chats[index].turns.append(Chat.Turn(asked: text, agent: Self.chatProgram(program)))
        chats[index].read = true
        keepChats()
        guard state == .connected, link != nil, !starting else {
            answered(id, turn, with: Phone.noAnswer, failed: true)
            return
        }
        let chat = chats[index]
        let tag = "\(id.uuidString.prefix(8))-\(turn)"
        let command = Phone.chatCommand(agent: program, chat: chat, turn: turn, tag: tag)
        await launch(Launch(command: command, prompt: text, chat: id))
        Task { await self.awaitAnswer(to: id, turn: turn, tag: tag, page: chat.name, program: program) }
    }

    /// The line a shell runs for one turn: the question and the agent's answer go on the end of
    /// the chat's page, between marks this device finds the answer by, and the shell ends.
    static func chatCommand(agent: String, chat: Chat, turn: Int, tag: String) -> String {
        let asked = chat.turns[turn - 1].asked
        let page = quoted("\(chatsFolder)/\(chat.name).md")
        return [
            "mkdir -p \(chatsFolder)",
            "printf '%s\\n\\n<!-- reply \(tag) -->\\n' \(quoted("**You:** " + asked)) >> \(page)",
            "\(chatInvocation(agent: agent, chat: chat, turn: turn)) >> \(page) 2>/dev/null",
            "printf '\\n<!-- end \(tag) -->\\n\\n' >> \(page)",
            "exit",
        ].joined(separator: "; ")
    }

    /// A chat's page name: the day and time, then the first words asked, as a file may be named.
    static func chatName(for asked: String, at date: Date, id: UUID) -> String {
        let stamp = DateFormatter()
        stamp.locale = Locale(identifier: "en_US_POSIX")
        stamp.dateFormat = "yyyy-MM-dd HHmm"
        let plain = asked.unicodeScalars.map { scalar in
            CharacterSet.alphanumerics.contains(scalar) && scalar.isASCII ? Character(scalar) : " "
        }
        let words = String(plain).split(separator: " ").prefix(6).joined(separator: " ")
        let title = (stamp.string(from: date) + " " + words.prefix(40)).trimmingCharacters(in: .whitespaces)
        // Repeated prompts within one minute still belong to different chats.
        return title + " " + id.uuidString.prefix(8).lowercased()
    }

    /// The answer in a chat page's text: what lies between the turn's two marks, once both are
    /// there.
    static func answer(in page: String, tag: String) -> String? {
        guard let start = page.range(of: "<!-- reply \(tag) -->"),
            let end = page.range(of: "<!-- end \(tag) -->", range: start.upperBound..<page.endIndex)
        else { return nil }
        return page[start.upperBound..<end.lowerBound].trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Reads the chat's page every two seconds until the turn's answer is in it.
    private func awaitAnswer(to id: UUID, turn: Int, tag: String, page: String, program: String) async {
        for _ in 0..<300 {
            try? await Task.sleep(for: .seconds(2))
            guard chats.contains(where: { $0.id == id && $0.turns.count == turn && $0.waiting }) else { return }
            guard let item = await file(named: page, in: [Phone.chatsFolder]),
                let text = await text(of: item),
                let answer = Phone.answer(in: text, tag: tag)
            else { continue }
            let message = answer.isEmpty ? Phone.nothingSaid(by: program) : answer
            answered(id, turn, with: message, read: false, failed: answer.isEmpty)
            return
        }
        answered(id, turn, with: Phone.noAnswer, read: false, failed: true)
    }

    private func answered(_ id: UUID, _ turn: Int, with answer: String, read: Bool = true, failed: Bool = false) {
        guard let index = chats.firstIndex(where: { $0.id == id }), chats[index].turns.count == turn, chats[index].waiting
        else { return }
        chats[index].turns[turn - 1].failed = failed
        chats[index].turns[turn - 1].answer = answer
        chats[index].turns[turn - 1].at = Date()
        chats[index].read = read
        keepChats()
    }

    /// The person is looking at a chat.
    public func readChat(_ id: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == id }), !chats[index].read else { return }
        chats[index].read = true
        keepChats()
    }

    public func clearChat(_ id: UUID) {
        chats.removeAll { $0.id == id }
        keepChats()
    }

    private func keepChats() {
        keep.chats = chats.filter { !$0.turns.isEmpty }
    }

    /// The end of a file's text, read now: its last quarter of a megabyte.
    private func text(of item: Item) async -> String? {
        reading.insert(item.id)
        texts[item.id] = nil
        let from = max(0, (item.size ?? 0) - 256 * 1024)
        try? await link?.ask(.read(file: item.id, from: from, length: Phone.pieceBytes))
        for _ in 0..<50 where texts[item.id] == nil {
            try? await Task.sleep(for: .milliseconds(100))
        }
        reading.remove(item.id)
        return texts.removeValue(forKey: item.id).map { String(decoding: $0, as: UTF8.self) }
    }

    /// How many rows wait on the person: unopened ones, and sessions that need an answer.
    public var waiting: Int {
let needing = Set(running.filter { $0.activity == .needsYou }.map(\.id))
        let unread = notes.filter { note in
            !note.read && !(note.session.map(needing.contains) ?? false)
        }
        return unread.count + chats.filter { !$0.read }.count + needing.count
    }

    // MARK: Followed folders

    /// The path of the file `file` from the top of the drive, once its folder has been listed.
    func drivePath(of file: String) -> String? { filePaths[file] }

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
        await items(at: path)?.first { !$0.isFolder && $0.kind != "terminal" && ($0.fileName == name || $0.name == name) }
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
        fetched[item.id] = item
        fetches[item.id] = .fetching(received: 0, size: item.size ?? 0)
        send(.read(file: item.id, from: 0, length: Phone.pieceBytes))
    }

    /// Lets go of the file `id` and this device's copy of it.
    public func discard(_ id: String) {
        colouredFiles[id] = nil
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
        charts = charts.filter { $0.key.file != file }
    }

    // MARK: Live pages

    /// Whether the computer runs HTML files as live pages whose web views are here.
    public var runsLivePages: Bool { can.contains("live") }

    /// Asks the computer to run the HTML file `file` as a live page. `lived` gains the answer.
    public func openLive(_ file: String) {
        makeRoom(for: file)
        if case .running(let old)? = lived[file] { close(old) }
        lived[file] = .opening
        send(.live(file: file))
    }

    /// Closes the live page of `file`, which left the screen. One still on its way is closed
    /// when it comes (`tookLive`).
    public func closeLive(_ file: String) {
        guard case .running(let page)? = lived.removeValue(forKey: file) else { return }
        close(page)
    }

    /// Tells the computer it need not run `page` any longer.
    private func close(_ page: LivePage) {
        liveViews[page.live] = nil
        send(.closeLive(live: page.live))
    }

    /// The computer runs `file` as `page`. It takes the place of a page of the file that ran
    /// before, as after the link came back; one no screen waits for any longer is closed, so the
    /// computer never runs a page nobody shows.
    private func tookLive(_ page: LivePage, of file: String) {
        switch lived[file] {
        case .opening?:
            lived[file] = .running(page)
        case .running(let old)?:
            close(old)
            lived[file] = .running(page)
        case .refused?, nil:
            close(page)
        }
    }

    /// Hands the answers and changes of live page `live` to `view` from now on.
    func answer(_ live: String, to view: LiveAnswering) {
        liveViews[live] = LiveViewHold(view: view)
    }

    /// Passes a request of live page `live`'s web view to the computer. One that can't go fails
    /// at once: no answer would come.
    func fetch(_ live: String, request: Int, url: String, range: String?) {
        send(.fetch(live: live, request: request, url: url, range: range)) { [weak self] why in
            self?.liveViews[live]?.view?.unsent(request, why: why)
        }
    }

    /// Asks for the rest of an answer's body from byte `from`.
    func fetchMore(_ live: String, request: Int, from: Int) {
        send(.fetchMore(live: live, request: request, from: from)) { [weak self] why in
            self?.liveViews[live]?.view?.unsent(request, why: why)
        }
    }

    /// Asks again for each live page that was open or asked for when the link ended: the
    /// computer ran them for that link only, so each comes back as a new page, whose web view
    /// loads it again. Until then the old one stays on screen, and is told that what it asks
    /// for is gone. A computer that runs no live pages sends the file instead.
    private func resumeLive() {
        for (file, lives) in lived where lives != .refused {
            if runsLivePages {
                send(.live(file: file))
            } else {
                lived[file] = .refused
            }
        }
    }

    // MARK: Pages

    /// Asks whether `file` is shown as pages. `paged` gains the answer.
    public func askPages(of file: String) {
        send(.pages(file: file))
    }

    /// Asks what page `page` of `file` draws `width` points wide, unless it is known.
    public func askPage(_ page: Int, of file: String, width: Double) {
        let key = PageKey(file: file, page: page)
        guard marks[key] == nil || pageWidths[key] != width else { return }
        pageWidths[key] = width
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
        let key = PageKey(file: file, page: page)
        pageWidths[key] = nil
        fields[key] = nil
        guard let drawn = marks.removeValue(forKey: key) else { return }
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
        pageWidths = pageWidths.filter { $0.key.file != file }
        fields = fields.filter { $0.key.file != file }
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
