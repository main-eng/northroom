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

    /// The computer this device shows. `nil` shows the scan screen.
    public internal(set) var computer: Computer?
    /// The person's other computers, which Settings turns to (`Family`).
    public internal(set) var others: [Computer] = []
    public internal(set) var state = State.connecting {
        didSet { if state == .connected { lags = false } }
    }
    /// The computer is not there, and has not been for longer than reaching it takes: what the
    /// screens last showed may be old, and they say so. Before that they stand as they were, since
    /// a word that comes and goes in a blink is only in the way.
    public internal(set) var lags = false
    public private(set) var sessions: [Session] = []
    /// Whether the computer has said on this link which sessions run. Before that `sessions` is what it
    /// said last, or nothing, and tells of none that it ended.
    private(set) var toldSessions = false
    /// The computer's skin for the phone's light and dark looks, once it has said (`Skin`).
    public internal(set) var looks: Looks?
    /// The skin it said last, whose files may still be on their way.
    @ObservationIgnored var looksComing: Looks?
    /// Those files.
    let gallery = Gallery()
    /// The watched terminal's screen, once the computer has sent it.
    public private(set) var screen: Screen?
    /// Set when the watched session ended.
    public private(set) var gone = false
    /// The inbox, in the order its rows came: a row a session.
    public private(set) var notes: [Note] = []
    /// The command that starts the agent a new conversation is with: the one last used here.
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
    /// The folders the computer watches for this phone beside the top of the drive, by their paths:
    /// those of files that were not there when they were looked for.
    @ObservationIgnored var foldersWatched: Set<String> = []
    /// The parts so far of what one of them holds, or the top.
    @ObservationIgnored var listing = ""
    /// How many times the computer said what one of them holds.
    var timesListed = 0
    /// How tall what each of them holds is, by its path, once it was drawn here.
    var holds: [String: CGFloat] = [:]
    /// How near each of them is to sight.
    @ObservationIgnored var widgetsNear: [String: Nearness] = [:]
    /// Those of them that run here, the one that came near longest ago first.
    @ObservationIgnored var widgetsRun: [String] = []
    /// The web view of each live page, by the page's name on the computer: it takes the page's
    /// answers and changes.
    @ObservationIgnored private(set) var liveViews: [String: LiveViewHold] = [:]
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
    /// Why the last pairing did not work: on the scan screen, or over the tabs of the computer it has.
    public internal(set) var notice: String?
    public private(set) var pairing = false
    /// The messages the computer takes beyond the first set (`welcome`'s `can`).
    public internal(set) var can: Set<String> = []
    /// What has come of each session's history, by session.
    public private(set) var conversations: [String: Conversation] = [:]
    /// The session whose conversation is on screen (`hear`).
    private(set) var hearing: String?
    /// How each session's agent's own voice stands, as the computer last said.
    var voices: [String: AgentVoice] = [:]
    /// The call that is on.
    var call: Call?
    /// Why the last call ended, until its conversation has shown it.
    var callFailed: CallFailure?
    /// Makes what carries the sound of a call; `nil` where nothing can.
    @ObservationIgnored var lineForCall: (@MainActor () -> any CallLine)? = Phone.soundLine
    /// The sessions the computer said have no history to read: their terminals show.
    public private(set) var unread: Set<String> = []
    /// The parts of a history one ask is for.
    private static let historyParts = 40
    /// What is being typed over now: a cell, a run or a field.
    public internal(set) var typing: Typing?
    /// The fields of a PDF's form on each page that is on screen.
    public internal(set) var fields: [PageKey: [FormField]] = [:]
    /// The changes each file took here, oldest first, to take back one after another.
    public internal(set) var madeHere: [String: [Made]] = [:]
    /// How the last save of each text file typed in here went.
    public internal(set) var saves: [String: Save] = [:]
    /// The change each file was asked to take and has not answered, and whether it takes one back.
    var pending: [String: (made: Made, back: Bool)] = [:] {
        didSet { for file in pending.keys where oldValue[file] == nil { notMade[file] = nil } }
    }
    /// Why each file did not take the last tick or undo made here, until the next change of it.
    var notMade: [String: String] = [:]
    /// Each file as it was when what is here of it was read or written, for the next write.
    var stamps: [String: Stamp] = [:]
    /// How many times something came from outside the app, which every open sheet gives way to.
    var timesCalled = 0
    /// The words of a message that was put away before it was sent.
    @ObservationIgnored var unsaid = ""
    /// The text files with words typed here that are not on their way yet.
    @ObservationIgnored var typedIn: Set<String> = []
    /// The text typed in each file while an earlier save of it is on its way.
    var unsaved: [String: Data] = [:]
    /// The text of each file that is on its way to the computer.
    var saving: [String: Data] = [:]
    /// The width each page on screen was asked for, to ask again after a change.
    var pageWidths: [PageKey: Double] = [:]
    /// The pages (Markdown) typed in as they are laid out, by file.
    public internal(set) var typedPages: [String: PageModel] = [:]
    /// Each source file open here in its colours, once the computer has said (`Colours`).
    public internal(set) var colouredFiles: [String: ColouredFile] = [:]
    /// What each chart on screen draws, at the size it was last asked for (`Charts`).
    public internal(set) var charts: [ChartKey: ChartDrawing] = [:]
    /// The diagrams shown here, as far as they have come (`Diagrams`).
    public internal(set) var diagrams: [DiagramKey: Diagram] = [:]
    /// Those of them that were asked for, the newest last.
    @ObservationIgnored var diagramsAsked: [DiagramKey] = []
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

    @ObservationIgnored private(set) var keep: Keep
    private(set) var link: Link?
    /// The person's other computers are being told who the devices are.
    @ObservationIgnored var telling: Task<Void, Never>?
    /// The set the computer was last told, on this link.
    @ObservationIgnored var setTold: DeviceSet?
    /// Counts the connections begun. One that ends after a newer was begun changes nothing: an
    /// old one failing must not say the computer can't be reached while the new one holds.
    private var attempt = 0
    /// Whether the newest of them is still being made.
    private var dialling = false
    /// Whether the app is put away, or locked: it holds no link.
    private var rests = false
    /// Waits as long as reaching the computer takes, to say that it `lags`.
    private var waitingLong: Task<Void, Never>?
    private static let reachedWithin: Duration = .seconds(1)
    /// How many times the computer was reached and found what is open. What was asked with no link is
    /// asked at the next.
    private(set) var reached = 0
    /// The files with a screen here, by id.
    @ObservationIgnored var shown: Set<String> = []
    /// The folders of what is open that were not listed yet over this link.
    @ObservationIgnored private var unlisted: Set<String> = []
    /// The folders asked for over this link. A computer that started again knows what is in a folder
    /// once it has listed it.
    @ObservationIgnored private var listedNow: Set<String> = []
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
    private struct Launch {
        let id = UUID()
        var command: String
        var prompt: String
    }

    private var asking: Launch?
    var starting: Bool { asking != nil }
    var readingPlaces: [String: Int] = [:]
    /// The folder each thing listed is in and its name, by its id, to say where it is from the top.
    private var parents: [String: (folder: String?, name: String)] = [:]
    /// How many times each folder has been listed, for a wait on the next.
    private var listings: [String: Int] = [:]
    /// What each session was last seen doing, so a change is told once.
    private var lastActivity: [String: Activity] = [:]
    /// The most notes kept.
    private static let notesKept = 200

    /// A computer whose pairing link was opened while another is paired.
    public struct Offered: Equatable, Sendable {
        let link: String
        /// The name the link gives, which whoever made the link chose.
        public let name: String
    }

    /// The computer waiting for the person to say whether it is one of theirs.
    public internal(set) var offered: Offered?

    public convenience init() { self.init(keep: Keep()) }

    init(keep: Keep) {
        self.keep = keep
        computer = keep.computer
        others = keep.others
        bar = keep.bar
        agent = keep.agent
        remember()
    }

    /// What was kept of the computer that is shown is on screen.
    private func remember() {
        bar = keep.bar
        notes = keep.notes
        looks = keep.looks
        home = keep.home
        holds = keep.holds
        can = keep.can
    }

    // MARK: Pairing and connecting

    /// Takes a pairing link opened from outside the app. Anything can open one, a web page or a
    /// message as well as the camera, so while a computer is paired it is only `offered`: the
    /// person says whether it is one of theirs (`answer(offered:)`), since it then reaches the others.
    public func opened(link text: String) async {
        guard !pairing, let invite = Invite(link: text) else { return }
        guard computer != nil else { return await pair(link: text) }
        offered = Offered(link: text, name: invite.host)
    }

    /// The person's answer to the computer `offered`.
    public func answer(offered yes: Bool) async {
        guard let link = offered?.link else { return }
        offered = nil
        if yes { await pair(link: link) }
    }

    /// Pairs with the computer a scanned or opened pairing link names, and shows it once it took the
    /// code. One paired before stays one of the person's, and the two are told of each other.
    public func pair(link text: String) async {
        guard !pairing, let invite = Invite(link: text) else { return }
        pairing = true
        defer { pairing = false }
        notice = nil
        let new = Computer(invite: invite)
        guard let old = computer else {
            // One that knows a computer is one of the person's since before now: were it taken out,
            // and had not heard, it would come back by this.
            keep.joined = DeviceSet.now()
            return await connect(to: new, code: invite.code)
        }
        do {
            let made = try await dial(new, as: keep.secret(), code: invite.code)
            await turn(to: new)
            await joined(new, by: made)
            if rests { await rest() }
        } catch {
            var why = "Couldn't reach that computer."
            if case LinkError.refused = error { why = "That code no longer works." }
            // Unless the person had this phone forget it meanwhile.
            if computer != nil { why += " This phone still shows \(old.name.isEmpty ? "yours" : old.name)." }
            notice = why
        }
    }

    /// Connects when the app comes to the front.
    public func wake() async {
        rests = false
        guard let computer, link == nil, !dialling else { return }
        await connect(to: computer, code: nil)
    }

    /// Lets the link go when the app leaves the front, so the computer's terminal takes its own
    /// size back.
    public func rest() async {
        rests = true
        // One still being made is let go once it is.
        attempt += 1
        dialling = false
        waitingLong?.cancel()
        lags = false
        keep.holds = holds
        // Before the link is let go: the app may be back, and connect anew, while that goes on.
        if computer != nil { state = .connecting }
        await drop()
    }

    /// Keeps the addresses the computer was reached at, to dial first from now on.
    private func learn(from link: Link) async {
        let reached = await link.reachedAt
        guard var known = computer else { return }
        for at in reached.reversed() { known.reached(at: at) }
        guard known != computer else { return }
        keep.computer = known
        computer = known
    }

    /// Shows `other`, one of the person's computers. What is kept of the one shown until now is there
    /// when the person turns back to it.
    public func show(_ other: Computer) async {
        guard other.key != computer?.key, let known = others.first(where: { $0.key == other.key })
        else { return }
        await turn(to: known)
        await connect(to: known, code: nil)
    }

    /// Lets go of the computer that is shown for `next`, which is shown now, though not reached yet.
    private func turn(to next: Computer) async {
        guard let old = computer, old.key != next.key else { return }
        await letGo()
        keep.holds = holds
        others.removeAll { $0.key == next.key }
        // It was reached at another address than it is known by, for all that is known here.
        others.append(computer ?? old)
        keep.others = others
        keep.turn(from: old.key, to: next.key)
        keep.computer = next
        computer = next
        empty()
        remember()
    }

    /// Takes the computer that is shown out of the person's devices: the others hear of it from this
    /// phone, which shows the next. With no other, the phone forgets all and can be paired anew.
    public func forget() async {
        guard let left = computer, let next = others.first else { return await forgetAll() }
        if can.contains("notify") { try? await link?.ask(.notify(token: nil, sandbox: false, key: nil)) }
        await turn(to: next)
        // Whatever time it says it was paired at: its clock may be ahead of this one.
        takeOut(left, at: max(DeviceSet.now(), left.joined ?? 0))
        await connect(to: next, code: nil)
    }

    private func forgetAll() async {
        hangUp()
        if let link, can.contains("notify") || can.contains("set") {
            // The computer stops sending notices to a phone that has left it, and lists it no more:
            // this one is another device once it is paired again, by a key of its own.
            if can.contains("notify") { try? await link.ask(.notify(token: nil, sandbox: false, key: nil)) }
            if can.contains("set"), let left = leaves { try? await link.ask(.set(left)) }
            // Time for it to leave before the link closes.
            try? await Task.sleep(for: .milliseconds(300))
        }
        NoticeKey.forget()
        await letGo()
        keep.forget()
        computer = nil
        others = []
        bar = Bar()
        empty()
        gallery.empty()
    }

    /// Ends the link, and any still being made once it is.
    private func letGo() async {
        hangUp()
        attempt += 1
        dialling = false
        telling?.cancel()
        await drop()
    }

    /// Nothing of the computer that was shown is on screen any more.
    private func empty() {
        pagePauses.values.forEach { $0.cancel() }
        pagePauses = [:]
        typedPages = [:]
        notes = []
        readingPlaces = [:]
        parents = [:]
        lastActivity = [:]
        sessions = []
        home = nil
        can = []
        tabsFollowed = TabsFollowed()
        foldersWatched = []
        widgetsNear = [:]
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
        voices = [:]
        callFailed = nil
        unread = []
        // The next computer says its own skin, or the phone keeps the system's colours.
        looks = nil
        looksComing = nil
        gallery.stop()
    }

    private func drop() async {
        asking = nil
        toldSessions = false
        let waiting = receipts
        receipts.removeAll()
        for reply in waiting.values { reply.finish(nil) }
        forgetAskedDiagrams()
        // No answer comes on another link for what a live page asked on this one.
        for hold in liveViews.values { hold.view?.linkEnded() }
        listening?.cancel()
        listening = nil
        guard let old = link else { return }
        link = nil
        setTold = nil
        await learn(from: old)
        await old.close()
    }

    private func connect(to computer: Computer, code: String?) async {
        attempt += 1
        let mine = attempt
        dialling = true
        defer { if mine == attempt { dialling = false } }
        await drop()
        state = .connecting
        waitLong()
        do {
            let made = try await dial(computer, as: keep.secret(), code: code)
            // A newer connection was begun while this one was made: it is let go.
            guard mine == attempt else {
                await made.link.close()
                return
            }
            await joined(computer, by: made)
        } catch LinkError.refused(let why, let when) {
            if mine == attempt { await turnedAway(pairing: code != nil, isOut: isOut(why, since: when)) }
        } catch {
            guard mine == attempt else { return }
            if code != nil { notice = "Couldn't reach the computer. Try the code again." }
            state = .unreachable
            lags = true
        }
    }

    /// A link a computer took this device's greeting on.
    private struct Greeted: Sendable {
        let link: Link
        /// The computer's name, as it says it.
        let host: String
        /// What was asked of it with the greeting.
        let asked: Wanted
    }

    private func dial(_ computer: Computer, as secret: Data, code: String?) async throws -> Greeted {
        let name = Phone.deviceName
        return try await within(seconds: 15) {
            let link = try await Link(secret: secret, computer: computer)
            let asked = code == nil ? await self.wantedFirst : Wanted()
            let host = try await link.greet(code: code, deviceName: name, with: asked.asks)
            return Greeted(link: link, host: host, asked: asked)
        }
    }

    /// `computer` is this device's now, on the link `made`.
    private func joined(_ computer: Computer, by made: Greeted) async {
        let (link, asked) = (made.link, made.asked)
        var known = computer
        if !made.host.isEmpty { known.name = made.host }
        keep.computer = known
        self.computer = known
        self.link = link
        can = await link.can
        keep.can = can
        listing = ""
        listedNow = []
        state = .connected
        listening = Task { await self.listen(to: link) }
        if let watching {
            try? await link.ask(
                .watch(session: watching.session, columns: watching.columns, lines: watching.lines))
        }
        resumeLive(lived.keys.filter { parents[$0] == nil && !(runsLivePages && asked.live.contains($0)) })
        unlisted = Set(openFiles.compactMap { parents[$0] }.map { $0.folder ?? Phone.top })
        for file in openFiles { if let above = parents[file] { list(downTo: above.folder) } }
        if unlisted.isEmpty { resumeFiles() }
        if asked.folders != foldersWatched || !showsHome { watchFolders() }
        Notices.shared.phone = self
        tellSet()
        await tellNotices()
        Task { await Notices.shared.ask() }
    }

    /// Says that the computer lags once it was not reached in the time that takes.
    private func waitLong() {
        waitingLong?.cancel()
        waitingLong = Task { [weak self] in
            do { try await Task.sleep(for: Phone.reachedWithin) } catch { return }
            guard let self, self.state != .connected else { return }
            self.lags = true
        }
    }

    /// What the screens want as soon as there is a link.
    struct Wanted: Sendable {
        /// The files to run as live pages.
        var live: Set<String> = []
        /// The folders to follow beside the top of the drive; `nil` when none was asked for.
        var folders: Set<String>?
        var asks: [Ask] = []
    }

    /// The pages of Home to run, those in sight first, and Home itself: asked for with the greeting
    /// of a computer that took both when it was last reached.
    var wantedFirst: Wanted {
        guard showsHome else { return Wanted() }
        let near = { (file: String) in self.widgetsNear[file] ?? .away }
        let live = lived.filter { $0.value != .refused && widgetsNear[$0.key] != nil }.map(\.key)
            .sorted { (near($1), $0) < (near($0), $1) }
        return Wanted(
            live: Set(live), folders: foldersWatched,
            asks: live.map { .live(file: $0) } + [.folders([""] + foldersWatched.sorted())])
    }

    /// Asks again for what is shown of each file, which may have changed while there was no link. One
    /// that came whole is brought again if its folder says it changed (`listedAgain`).
    private func resumeShown() {
        for file in Set(tabled.keys).union(paged.keys) where pending[file] == nil { refresh(file) }
    }

    /// The files with a screen here, or something of which is on its way, by id.
    private var openFiles: Set<String> {
        shown.union(fetches.keys).union(typedPages.keys).union(saving.keys)
    }

    /// Goes on with every open file, once the folders they are in were listed.
    private func resumeFiles() {
        resumeFetches()
        resumeLive(lived.keys.filter { parents[$0] != nil })
        resumeChanges()
        resumeTypedPages()
        resumeShown()
        reached += 1
    }

    /// `items`, which the computer listed in `folder`, each open file called as it is here. One that was
    /// written anew, as most programs save, is another to a computer whose app started again since: it
    /// is known by its name.
    private func calledHere(_ items: [Item], in folder: String?) -> [Item] {
        var items = items
        let ids = Set(items.map(\.id))
        for file in openFiles where !ids.contains(file) {
            guard let place = parents[file], place.folder == folder,
                let at = items.firstIndex(where: { !$0.isFolder && $0.fileName == place.name })
            else { continue }
            let name = items[at].id, before = sending
            items[at].id = file
            // After what was asked of it by the name it had, and before what is asked now.
            sending = Task { [link] in
                await before?.value
                await link?.call(file, name)
            }
        }
        return items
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

    /// The computer refused: the code is spent, or it has forgotten this device. One of the person's
    /// that has only not heard of this phone yet, which `isOut` when the person took it out, is asked
    /// again later.
    private func turnedAway(pairing: Bool, isOut: Bool) async {
        if !pairing, let left = computer, let next = others.first {
            guard left.device == nil || isOut else {
                state = .unreachable
                lags = true
                return
            }
            await turn(to: next)
            letGo(of: left)
            notice = "\(left.name.isEmpty ? "That computer" : left.name) no longer knows this phone."
            return await connect(to: next, code: nil)
        }
        await forgetAll()
        notice =
            pairing
            ? "That code no longer works. Choose Connect Device… again for a new one."
            : "The computer no longer knows this phone. Pair again."
    }

    private func listen(to link: Link) async {
        let since = ContinuousClock.now
        while !Task.isCancelled, let tell = try? await link.next() {
            guard !Task.isCancelled, self.link === link else { return }
            take(tell)
        }
        guard !Task.isCancelled, self.link === link, let computer else { return }
        // The link ended on its own: try once more before saying so, unless it ended as soon as it was
        // made. Not from here, which ends as the old link is let go.
        let lasted = since.duration(to: .now) > Phone.reachedWithin
        Task {
            guard self.link === link else { return }
            if lasted { return await connect(to: computer, code: nil) }
            await drop()
            state = .unreachable
            lags = true
        }
    }

    func take(_ tell: Tell) {
        switch tell {
        case .receipt(let token, let ok, let value):
            receipts.removeValue(forKey: token)?.finish(ok ? (value ?? "") : nil)
        case .sessions(let running):
            sessions = running
            toldSessions = true
            forgetEnded()
            endCallOfEnded()
            noteChanges(in: running)
        case .set(let said): if let computer { heard(said, from: computer.key) }
        case .look(let said): tookLooks(said)
        case .art(let name, let from, let size, let piece): tookArt(name, from: from, size: size, piece)
        case .noArt(let name): noArt(name)
        case .screen(let session, let shown) where session == watching?.session: screen = shown
        case .gone(let session) where session == watching?.session: gone = true
        case .started(let session):
            guard let ask = asking else { return }
            asking = nil
            let running = sessions.first { $0.id == session }
            lastActivity[session] = .working
            note(
                Note(
                    session: session, name: running.map(Phone.title) ?? "Terminal",
                    activity: .working, doing: ask.prompt))
            say(ask.command, to: session)
        case .folder(let folder, let name, let listed):
            let items = calledHere(listed, in: folder)
            folders[folder ?? Phone.top] = .listed(name: name, items: items)
            for item in items {
                parents[item.id] = (folder, item.isFolder ? item.name : item.fileName)
                listedAgain(item)
            }
            wasListed(folder)
        case .noFolder(let folder):
            folders[folder ?? Phone.top] = .gone
            wasListed(folder)
        case .bytes(let file, let picture?, let from, let size, let data):
            arrived(picture: PictureKey(file: file, picture: picture), from: from, size: size, data)
        case .bytes(let file, nil, _, _, let data) where file == tabsFollowed.file: tookTabs(data)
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
        case .history(let session, let conversation, let from, let total, let parts, let voice):
            if let voice { tookVoice(voice, of: session) }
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
        case .listing(let folder, let at, let part, let more):
            tookListing(of: folder, at: at, part, more: more)
        case .live(let file, let page): tookLive(page, of: file)
        case .noLive(let file) where lived[file] == .opening:
            lived[file] = .refused
            if widgetsNear[file] != nil { watchFolder(of: file) }
        case .fetched(let live, let piece): liveViews[live]?.view?.take(piece)
        case .liveChanged(let live, let reload): liveViews[live]?.view?.changed(reload: reload)
        case .blocks(let file, let page): tookBlocks(page, of: file)
        case .blocksChanged(let file): lookAgain(at: file)
        case .noBlocks(let file): refusedBlocks(file)
        case .colours(let file, let units, let colours):
            colouredFiles[file] = .coloured(units: units, colours)
        case .noColours(let file): colouredFiles[file] = .plain
        case .chart(let file, let sheet, let chart, let width, let height, let marks):
            tookChart(
                ChartKey(file: file, sheet: sheet, chart: chart),
                ChartDrawing(width: width, height: height, marks: marks))
        case .noChart(let file, let sheet, let chart):
            tookChart(ChartKey(file: file, sheet: sheet, chart: chart), nil)
        case .diagram(let token, let sketches): tookDiagram(token, .drawn(sketches))
        case .noDiagram(let token, let why): tookDiagram(token, .refused(why))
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

    /// Whether the computer says what is new in the conversation on screen as it is said. One from
    /// before that is asked again and again.
    var tellsOfTheSaid: Bool { can.contains("hear") }

    /// `session`'s conversation is on screen: what was said in it is asked for, and the computer
    /// says what is new in it until `leaveHearing`.
    func hear(_ session: String) async {
        hearing = session
        await readHistory(of: session)
    }

    func leaveHearing(_ session: String) {
        guard hearing == session else { return }
        hearing = nil
        // What a call needs to connect, and that it ended, is told with what is said.
        if tellsOfTheSaid, call?.session != session { send(.hear(session: nil)) }
    }

    /// Asks what was said in `session`: the newest parts, or with some here already, the last
    /// of them (it may have grown) and what came since.
    public func readHistory(of session: String) async {
        guard readsHistory else { return }
        let known = conversations[session].flatMap { $0.parts.isEmpty ? nil : $0.end - 1 }
        let count = Phone.historyParts
        try? await link?.ask(
            hearing == session && tellsOfTheSaid
                ? .hear(session: session, from: known, count: count, grounds: saidGrounds)
                : .history(session: session, from: known, count: count, grounds: saidGrounds))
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

    /// Stops what `session`'s agent is doing, as Escape does on the computer. It can be written
    /// to again at once.
    func stop(_ session: String) {
        send(.press(session: session, key: .escape))
    }

    /// Started replies carry no request ID. Only one request can be in flight,
    /// and a late reply must never receive the next request's command.
    private func launch(_ request: Launch) async {
        guard let link, asking == nil else { return }
        asking = request
        Task { [weak self, id = request.id] in
            try? await Task.sleep(for: .seconds(20))
            await self?.launchFailed(id)
        }
        do {
            try await link.ask(.start)
        } catch {
            await launchFailed(request.id)
        }
    }

    private func launchFailed(_ id: UUID) async {
        guard asking?.id == id else { return }
        asking = nil
        if let computer { await connect(to: computer, code: nil) }
    }

    /// Starts the agent on `prompt` in a new terminal at the top of the drive. The inbox gains the
    /// session when it runs.
    public func ask(_ prompt: String, using program: String? = nil) async {
        await launch(Launch(command: (program ?? agent) + " " + Phone.quoted(prompt.hasPrefix("-") ? " " + prompt : prompt), prompt: prompt))
    }

    /// What a session is called wherever it is named: its task when it says one, else who works in it
    /// and where.
    static func title(of session: Session) -> String {
        if let task = task(of: session) { return task }
        let name = session.agent.isEmpty ? session.name : session.agent
        let folder = folder(of: session)
        return folder.isEmpty || folder == name ? name : "\(name) · \(folder)"
    }

    /// The folder a session works in, unless what it is called says it.
    static func place(of session: Session) -> String? {
        let folder = folder(of: session)
        return folder.isEmpty || task(of: session) == nil ? nil : folder
    }

    private static func folder(of session: Session) -> String {
        session.folder.components(separatedBy: " / ").last ?? ""
    }

    /// The task in what a session says it does, as the computer finds it (`sessions::task_said`): not
    /// a program's own name, nor a place, as a shell's title is.
    static func task(of session: Session) -> String? {
        let doing = session.doing, said = doing.lowercased()
        let isName =
            said.isEmpty || session.name.lowercased().hasPrefix(said) || said == session.agent.lowercased()
        let isPlace =
            doing.hasPrefix("~") || doing.hasPrefix("/") || (doing.contains("@") && doing.contains(":"))
        return isName || isPlace ? nil : doing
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

    func begin(_ program: String) async throws -> String {
        let token = UUID().uuidString
        let ask = Ask.compose(token: token, program: program)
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
            guard let path = drivePath(of: id), !path.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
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
    private func note(_ note: Note) {
        var note = note
        if let old = notes.firstIndex(where: { $0.session == note.session }) {
            if note.doing.isEmpty { note.doing = notes[old].doing }
            notes.remove(at: old)
        }
        notes.append(note)
        if notes.count > Phone.notesKept { notes.removeFirst(notes.count - Phone.notesKept) }
        keep.notes = notes
    }

    /// The rows to show: a session that ended has none, as in the computer's own list. Until the
    /// computer has said which run, they stand as they were.
    var news: [Note] {
        toldSessions ? notes.filter { note in sessions.contains { $0.id == note.session } } : notes
    }

    /// Lets go of the rows of sessions that ended. A computer whose app is quitting says for a moment
    /// that none run, and its sessions are back with the next app: their rows are kept, or each would
    /// come back as news.
    private func forgetEnded() {
        guard !sessions.isEmpty, news.count < notes.count else { return }
        notes = news
        keep.notes = notes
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

    /// Tells of each session that has come to need the person or finished since it was last seen.
    private func noteChanges(in running: [Session]) {
        for session in running {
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
                Note(
                    session: session.id, name: Phone.title(of: session), activity: session.activity,
                    doing: session.doing))
        }
        lastActivity = lastActivity.filter { known in running.contains { $0.id == known.key } }
    }

    /// What the inbox last told of a session, when this run has not seen it yet.
    private func lastNoted(_ session: String) -> Activity? {
        notes.last { $0.session == session }?.activity
    }

    /// How many rows wait on the person: unopened ones, and sessions that need an answer.
    public var waiting: Int {
        let needing = Set(sessions.filter { $0.activity == .needsYou }.map(\.id))
        return news.count { !$0.read && !needing.contains($0.session) } + needing.count
    }

    // MARK: The drive's folders

    /// The path of the file `file` from the top of the drive, once its folder has been listed.
    func drivePath(of file: String) -> String? {
        way(to: file)?.map(\.name).joined(separator: "/")
    }

    /// The folders down to what is listed as `id`, and itself, once those above it have been listed.
    private func way(to id: String) -> [(id: String, name: String)]? {
        var way: [(String, String)] = []
        var next: String? = id
        while let id = next {
            guard let above = parents[id] else { return nil }
            way.insert((id, above.name), at: 0)
            next = above.folder
        }
        return way
    }

    private func wasListed(_ folder: String?) {
        let key = folder ?? Phone.top
        listings[key, default: 0] += 1
        if unlisted.remove(key) != nil, unlisted.isEmpty { resumeFiles() }
    }

    /// Lists the folders down to `folder`, or the top for `nil`, that were not over this link.
    private func list(downTo folder: String?) {
        let down = folder.map { way(to: $0)?.map(\.id) ?? [$0] } ?? []
        for id in [nil] + down where listedNow.insert(id ?? Phone.top).inserted { send(.list(folder: id)) }
    }

    /// Lists `folder` and waits for the answer, for a few seconds.
    private func listed(_ folder: String?) async -> Folder? {
        let key = folder ?? Phone.top
        let before = listings[key, default: 0]
        await list(folder: folder)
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

    /// The file `name` in the folder `path` names from the top, as the computer lists it now.
    public func file(named name: String, in path: [String]) async -> Item? {
        await items(at: path)?.first { !$0.isFolder && $0.kind != "terminal" && ($0.fileName == name || $0.name == name) }
    }

    // MARK: Files

    /// Asks for what is in `folder`, or at the top of the drive for `nil`. `folders` gains it.
    public func list(folder: String?) async {
        listedNow.remove(folder ?? Phone.top)
        list(downTo: folder)
    }

    /// Brings `item`'s file to this device a piece at a time. `fetches` follows it. Its folder is
    /// listed first, which says how the file is that comes (`listedAgain`).
    public func fetch(_ item: Item) {
        discard(item.id)
        stamps[item.id] = item.stamp
        if let above = parents[item.id] {
            listedNow.remove(above.folder ?? Phone.top)
            list(downTo: above.folder)
        }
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

    /// The computer listed `item` as it is now. A file here that was read as it was before is read
    /// again, unless words typed here would be lost: then the computer refuses them as they are
    /// saved, and the person is told.
    private func listedAgain(_ item: Item) {
        guard let stamp = item.stamp, let fetch = fetches[item.id], stamps[item.id] != stamp else { return }
        switch fetch {
        // What comes was asked for after this.
        case .fetching(received: 0, _): stamps[item.id] = stamp
        case .fetching: self.fetch(item)
        case .ready where !typedIn.contains(item.id) && [nil, .saved].contains(saves[item.id]): self.fetch(item)
        case .ready, .failed: break
        }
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

    /// Closes the live page of `file`, which left the screen. A widget that found no room may run
    /// in its place.
    public func closeLive(_ file: String) {
        endLive(file)
        runWidgets()
    }

    /// Ends the live page of `file`. One still on its way is closed when it comes (`tookLive`).
    func endLive(_ file: String) {
        widgetsRun.removeAll { $0 == file }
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
    /// computer ran them for that link only, so each comes back as a new page, which the web view
    /// of the old one loads in its place (`LiveWeb.run`). Until then what it showed stays on screen.
    /// A computer that runs no live pages sends the file instead.
    private func resumeLive(_ files: [String]) {
        for file in files where lived[file] != .refused {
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

    static var deviceName: String {
        #if canImport(UIKit)
            UIDevice.current.name
        #else
            Host.current().localizedName ?? "Device"
        #endif
    }
}

/// `work`'s result, or `LinkError.closed` when it takes longer than `seconds`.
func within<T: Sendable>(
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
