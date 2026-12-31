import Foundation

/// What this device asks the computer (docs/phone-link.md).
public enum Ask: Equatable, Sendable {
    case pair(code: String, name: String)
    case hello
    case resolve(token: String, session: String?, path: String)
    case compose(token: String, program: String)
    case message(token: String, session: String, bridge: String, text: String, files: [String])
    case upload(token: String, name: String, from: Int, data: Data, last: Bool)
    case decide(session: String, token: String, allow: Bool)
    /// Answers what `session`'s agent asks, as the offer named `token` showed it (`Asked`).
    /// Only of a computer whose `can` lists `answer`.
    case answer(session: String, token: String, given: Asked.Given)
    case watch(session: String, columns: Int, lines: Int)
    case leave
    /// Makes a terminal on the computer and starts its session, at the top of the drive.
    case start
    case type(session: String, text: String)
    /// Types `text` as keys pressed one after another, not as a paste.
    case keys(session: String, text: String)
    /// Lists what is in `folder`, or at the top of the drive for `nil`.
    case list(folder: String?)
    /// Reads up to `length` bytes from byte `from` of `file`, or of the picture numbered
    /// `picture` on its pages.
    case read(file: String, picture: Int? = nil, from: Int, length: Int)
    /// Asks which sheets `file` is shown as.
    case table(file: String)
    /// Asks for up to `count` rows of sheet `sheet` of `file` from row `from`.
    case rows(file: String, sheet: Int, from: Int, count: Int)
    /// Asks how many pages `file` has and their size.
    case pages(file: String)
    /// Asks what page `page` of `file` draws laid out `width` points wide.
    case page(file: String, page: Int, width: Double)
    case press(session: String, key: PressedKey)
    /// Moves through earlier output by `lines`, towards older output when positive.
    case scroll(session: String, lines: Int)
    /// Writes `data` into `file` from byte `from`, a piece of at most a megabyte. After the
    /// piece marked `last` the file is all of them, unless it is no longer as `was` says, or it
    /// is there though this was to make it (`isNew`).
    case write(file: String, from: Int, data: Data, last: Bool, was: Stamp?, isNew: Bool = false)
    /// Asks what a cell of a table is typed over.
    case cell(file: String, at: CellAt)
    case setCell(file: String, at: CellAt, text: String)
    /// Asks what a run of a document's text says, a run a page's words named.
    case run(file: String, run: String)
    case setRun(file: String, run: String, text: String)
    /// Fills in a field of a PDF's form: text, or a tick.
    case setField(file: String, page: Int, field: Int, text: String?, checked: Bool?)
    /// Asks for the text `file` holds though it is not text.
    case held(file: String)
    case setHeld(file: String, text: String)
    /// Turns a picture or a film a quarter turn.
    case turn(file: String, clockwise: Bool)
    /// Says where this device takes notices while it is not connected: at `token`, the address
    /// Apple gave it, sealed with `key` (32 bytes as hex). With no token it takes none.
    case notify(token: String?, sandbox: Bool, key: String?)
    /// The person's devices as this one knows them. Answered with `set`, now and whenever it changes
    /// there. Only of a computer whose `can` lists `set`.
    case set(DeviceSet)
    /// Asks what was said in `session`: up to `count` parts from part `from` on, else the ones
    /// just before part `before`, else the newest. Only of a computer whose `can` lists
    /// `history`. With `grounds`, what this device draws code on, what the agent said comes with
    /// its code blocks in their colours: only of a computer whose `can` lists `colours`.
    case history(
        session: String, before: Int? = nil, from: Int? = nil, count: Int, grounds: Grounds? = nil)
    /// Asks what was said in `session` as `history` does, and to be told what is new in it from
    /// then on: for the conversation on screen, one at a time. With no session none is told any
    /// more. Only of a computer whose `can` lists `hear`.
    case hear(session: String?, from: Int? = nil, count: Int = 0, grounds: Grounds? = nil)
    /// Calls the agent of `session` by its own voice, in `conversation`: `offer` is what the other
    /// end connects by (WebRTC's SDP). `token` names the call from then on. The answer comes in the
    /// `voice` of a `history`. Only of a computer whose `can` lists `call`.
    case call(token: String, session: String, conversation: String, offer: String)
    /// Ends the call `token`. Nothing answers it.
    case hangUp(token: String, session: String, conversation: String)
    /// Runs the HTML file `file` as a live page whose web view is on this device. Only of a
    /// computer whose `can` lists `live`.
    case live(file: String)
    /// Passes a request the web view of live page `live` made, numbered `request` here.
    case fetch(live: String, request: Int, url: String, range: String?)
    /// Asks for the rest of an answer's body, from byte `from`.
    case fetchMore(live: String, request: Int, from: Int)
    /// Closes live page `live`.
    case closeLive(live: String)
    /// Has the computer list these folders as they change, in place of those named before, and
    /// say how its drive looks: with none, only that (`Tell.home`). Only of a computer whose
    /// `can` lists `folders`.
    case folders([String])
    /// Asks for the page (Markdown) `file` as blocks to type in where they are laid out; with
    /// `revision`, the revision this device has, so the blocks come only when they changed.
    /// Only of a computer whose `can` lists `blocks`. With `grounds`, what this device draws code
    /// on, the page's code blocks come in their colours: only of a computer whose `can` lists
    /// `colours`.
    case blocks(file: String, revision: Int? = nil, grounds: Grounds? = nil)
    /// Sends batch `batch` of the steps typed in the page `file`, numbered here from 1.
    case editBlocks(file: String, batch: Int, steps: [BlockStep])
    /// Says this device left the page `file`.
    case closeBlocks(file: String)
    /// Asks for `file`, a source file shown as its text, in its colours on `grounds`. Only of a
    /// computer whose `can` lists `colours`.
    case colours(file: String, grounds: Grounds)
    /// Asks what chart `chart` of sheet `sheet` of `file` draws laid out `width` × `height`
    /// points, its data on `grounds`. Only of a computer whose `can` lists `charts`.
    case chart(
        file: String, sheet: Int, chart: Int, width: Double, height: Double, grounds: Grounds)
    /// Asks for the Mermaid diagram `source` drawn on what this device draws it on in its light and
    /// dark looks. Only of a computer whose `can` lists `diagrams`.
    case diagram(token: String, source: String, light: Paper, dark: Paper)
    /// Asks whether `file` is a 3D model, and for its still. Only of a computer whose `can`
    /// lists `models`.
    case model(file: String)
    /// Reads up to `length` bytes from byte `from` of the 3D model `file` made ready to draw
    /// here (`ModelScene`). Only of a computer whose `can` lists `models`.
    case scene(file: String, from: Int, length: Int)
    /// Up to `length` bytes from byte `from` of the file the last look calls `name` (`Looks.art`).
    case art(name: String, from: Int, length: Int)

    /// The message as the JSON the computer reads.
    public func encoded() -> Data { encoded([:]) }

    /// The message with each file called what `names` says.
    func encoded(_ names: [String: String]) -> Data {
        var fields: [String: Any]
        switch self {
        case .pair(let code, let name): fields = ["type": "pair", "code": code, "name": name]
        case .resolve(let token, let session, let path):
            var request: [String: Any] = ["type": "resolve", "token": token, "path": path]
            request["session"] = session
            fields = request
        case .compose(let token, let program):
            fields = ["type": "compose", "program": program, "token": token]
        case .message(let token, let session, let bridge, let text, let files):
            fields = ["type": "message", "token": token, "session": session, "bridge": bridge,
                      "text": text, "files": files]
        case .upload(let token, let name, let from, let data, let last):
            fields = ["type": "upload", "token": token, "name": name, "from": from,
                      "data": data.base64EncodedString(), "last": last]
        case .decide(let session, let token, let allow):
            fields = ["type": "decide", "session": session, "token": token, "allow": allow]
        case .answer(let session, let token, let given):
            var answer: [String: Any] = ["type": "answer", "session": session, "token": token]
            switch given {
            case .choice(let at): answer["choice"] = at
            case .answers(let answers):
                answer["answers"] = answers.map { given -> [String: Any] in
                    var fields: [String: Any] = [:]
                    if !given.picks.isEmpty { fields["picks"] = given.picks }
                    fields["words"] = given.words
                    return fields
                }
            }
            fields = answer
        case .hello: fields = ["type": "hello"]
        case .watch(let session, let columns, let lines):
            fields = ["type": "watch", "session": session, "columns": columns, "lines": lines]
        case .leave: fields = ["type": "leave"]
        case .start: fields = ["type": "start"]
        case .type(let session, let text): fields = ["type": "type", "session": session, "text": text]
        case .keys(let session, let text): fields = ["type": "keys", "session": session, "text": text]
        case .list(let folder?): fields = ["type": "list", "folder": folder]
        case .list(nil): fields = ["type": "list"]
        case .read(let file, let picture, let from, let length):
            var read: [String: Any] = ["type": "read", "file": file, "from": from, "length": length]
            if let picture { read["picture"] = picture }
            fields = read
        case .table(let file): fields = ["type": "table", "file": file]
        case .rows(let file, let sheet, let from, let count):
            fields = ["type": "rows", "file": file, "sheet": sheet, "from": from, "count": count]
        case .pages(let file): fields = ["type": "pages", "file": file]
        case .page(let file, let page, let width):
            fields = ["type": "page", "file": file, "page": page, "width": Int(width.rounded())]
        case .press(let session, let key):
            fields = ["type": "press", "session": session, "key": key.rawValue]
        case .scroll(let session, let lines):
            fields = ["type": "scroll", "session": session, "lines": lines]
        case .write(let file, let from, let data, let last, let was, let isNew):
            var write: [String: Any] = [
                "type": "write", "file": file, "from": from, "data": data.base64EncodedString(),
                "last": last,
            ]
            if let was { write["was"] = ["size": was.size, "changed": was.changed] }
            if isNew { write["new"] = true }
            fields = write
        case .cell(let file, let at):
            fields = at.fields(["type": "cell", "file": file])
        case .setCell(let file, let at, let text):
            fields = at.fields(["type": "set-cell", "file": file, "text": text])
        case .run(let file, let run): fields = ["type": "run", "file": file, "run": run]
        case .setRun(let file, let run, let text):
            fields = ["type": "set-run", "file": file, "run": run, "text": text]
        case .setField(let file, let page, let field, let text, let checked):
            var set: [String: Any] = ["type": "set-field", "file": file, "page": page, "field": field]
            if let text { set["text"] = text }
            if let checked { set["checked"] = checked }
            fields = set
        case .held(let file): fields = ["type": "held", "file": file]
        case .setHeld(let file, let text): fields = ["type": "set-held", "file": file, "text": text]
        case .turn(let file, let clockwise):
            fields = ["type": "turn", "file": file, "clockwise": clockwise]
        case .notify(let token, let sandbox, let key):
            var notify: [String: Any] = ["type": "notify", "sandbox": sandbox]
            notify["token"] = token
            notify["key"] = key
            fields = notify
        case .set(let devices): fields = devices.fields.merging(["type": "set"]) { $1 }
        case .history(let session, let before, let from, let count, let grounds):
            var history: [String: Any] = ["type": "history", "session": session, "count": count]
            history["before"] = before
            history["from"] = from
            history["grounds"] = grounds?.fields
            fields = history
        case .hear(let session, let from, let count, let grounds):
            var hear: [String: Any] = ["type": "hear"]
            if let session { (hear["session"], hear["count"]) = (session, count) }
            hear["from"] = from
            hear["grounds"] = grounds?.fields
            fields = hear
        case .call(let token, let session, let conversation, let offer):
            fields = [
                "type": "call", "token": token, "session": session, "conversation": conversation,
                "offer": offer,
            ]
        case .hangUp(let token, let session, let conversation):
            fields = [
                "type": "hang-up", "token": token, "session": session, "conversation": conversation,
            ]
        case .live(let file): fields = ["type": "live", "file": file]
        case .fetch(let live, let request, let url, let range):
            var fetch: [String: Any] = ["type": "fetch", "live": live, "request": request, "url": url]
            fetch["range"] = range
            fields = fetch
        case .fetchMore(let live, let request, let from):
            fields = ["type": "fetch-more", "live": live, "request": request, "from": from]
        case .closeLive(let live): fields = ["type": "close-live", "live": live]
        case .folders(let folders): fields = ["type": "folders", "folders": folders]
        case .blocks(let file, let revision, let grounds):
            var blocks: [String: Any] = ["type": "blocks", "file": file]
            blocks["revision"] = revision
            blocks["grounds"] = grounds?.fields
            fields = blocks
        case .editBlocks(let file, let batch, let steps):
            fields = [
                "type": "edit-blocks", "file": file, "batch": batch, "steps": steps.map(\.fields),
            ]
        case .closeBlocks(let file): fields = ["type": "close-blocks", "file": file]
        case .colours(let file, let grounds):
            fields = ["type": "colours", "file": file, "grounds": grounds.fields]
        case .chart(let file, let sheet, let chart, let width, let height, let grounds):
            fields = [
                "type": "chart", "file": file, "sheet": sheet, "chart": chart,
                "width": Int(width.rounded()), "height": Int(height.rounded()),
                "grounds": grounds.fields,
            ]
        case .diagram(let token, let source, let light, let dark):
            fields = [
                "type": "diagram", "token": token, "source": source, "light": light.fields,
                "dark": dark.fields,
            ]
        case .model(let file): fields = ["type": "model", "file": file]
        case .scene(let file, let from, let length):
            fields = ["type": "scene", "file": file, "from": from, "length": length]
        case .art(let name, let from, let length):
            fields = ["type": "art", "name": name, "from": from, "length": length]
        }
        if let file = fields["file"] as? String, let name = names[file] { fields["file"] = name }
        if let files = fields["files"] as? [String] { fields["files"] = files.map { names[$0] ?? $0 } }
        // Strings and whole numbers always encode.
        return (try? JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys])) ?? Data()
    }
}

/// A cell of a table: its sheet, row and column, each from 0.
public struct CellAt: Hashable, Sendable {
    public var sheet: Int
    public var row: Int
    public var column: Int

    public init(sheet: Int, row: Int, column: Int) {
        self.sheet = sheet
        self.row = row
        self.column = column
    }

    func fields(_ others: [String: Any]) -> [String: Any] {
        others.merging(["sheet": sheet, "row": row, "column": column]) { first, _ in first }
    }
}

/// A file's size and when it was last written, in milliseconds since 1970: what tells one
/// state of a file from the next.
public struct Stamp: Equatable, Sendable {
    public var size: Int
    public var changed: Int

    public init(size: Int, changed: Int) {
        self.size = size
        self.changed = changed
    }
}

/// A file or a folder in a folder the computer lists as it changes (`Ask.folders`).
public struct Listed: Decodable, Equatable, Sendable {
    public var name: String
    public var folder: Bool?
    var size: Int?
    var changed: Int?

    /// The file as it was then; `nil` for a folder.
    public var stamp: Stamp? {
        guard folder != true, let size, let changed else { return nil }
        return Stamp(size: size, changed: changed)
    }

    /// The whole list, out of the parts of a `Tell.listing` put together. `nil` for anything else.
    public static func all(in parts: String) -> [Listed]? {
        guard let packed = Data(base64Encoded: parts),
            // What Apple calls zlib is the bare deflate the computer packs with.
            let list = try? (packed as NSData).decompressed(using: .zlib)
        else { return nil }
        return try? JSONDecoder().decode([Listed].self, from: list as Data)
    }
}

/// A field of a PDF's form that can be filled in, placed as its page's marks are.
public struct FormField: Decodable, Equatable, Sendable {
    /// Which of its page's fields it is.
    public var field: Int
    /// Left, top, width and height.
    public var frame: [Double]
    /// What a text field says.
    public var text: String?
    /// Whether a check box is ticked.
    public var checked: Bool?
    /// The size a text field sets its text at.
    public var size: Double?
}

/// The voice an agent has of its own, as its maker gives it.
public struct AgentVoice: Decodable, Equatable, Sendable {
    /// It can be called.
    public var offers: Bool
    /// The last call to it.
    public var call: Called?

    public init(offers: Bool, call: Called? = nil) { (self.offers, self.call) = (offers, call) }

    public struct Called: Decodable, Equatable, Sendable {
        /// The token of the `call` that began it.
        public var id: String
        /// What this device connects by, once there is one.
        public var answer: String?
        /// Set once it is over: why, or nothing when it just ended.
        public var over: String?

        public init(id: String, answer: String? = nil, over: String? = nil) {
            (self.id, self.answer, self.over) = (id, answer, over)
        }
    }
}

/// The keys a phone's keyboard lacks.
public enum PressedKey: String, CaseIterable, Sendable {
    case enter, escape, tab, backspace, up, down, left, right, interrupt
}

public enum Activity: String, Codable, Sendable {
    case needsYou = "needs-you"
    case finished, working, idle
}

/// One permission offer, as a computer from before offers it: a grant for this once and a
/// rejection. Only a decision naming this exact offer can resolve it.
public struct Review: Codable, Equatable, Sendable, Identifiable {
    public var token: String
    public var title: String
    public var detail: String
    public var allow: Bool
    public var id: String { token }
}

/// What a session's agent asks the person, with every way the computer answers it: the choices
/// it gives with a request for leave, in the order the computer lists them, or its questions.
/// Only an answer naming this exact offer (`token`) is taken.
public struct Asked: Codable, Equatable, Sendable {
    public var token: String
    /// What leave is asked for, or what the questions are about.
    public var title: String
    /// What the step would do: the command it would run, or the change it would make.
    public var detail: String?
    /// The choices of a request for leave; the first is the one the computer lights.
    public var choices: [Choice]?
    public var questions: [Question]?

    public init(
        token: String, title: String, detail: String? = nil, choices: [Choice]? = nil,
        questions: [Question]? = nil
    ) {
        self.token = token
        self.title = title
        self.detail = detail
        self.choices = choices
        self.questions = questions
    }

    public struct Choice: Codable, Equatable, Sendable {
        public var name: String
        public init(name: String) { self.name = name }
    }

    /// One question: what it asks, the answers it offers, whether any number of them may be
    /// picked, and what the person's own words answer it with (`words`, `number` or `whole`),
    /// when they may.
    public struct Question: Codable, Equatable, Sendable {
        public var text: String
        public var picks: [Pick]
        public var many: Bool?
        public var words: String?

        public init(text: String, picks: [Pick], many: Bool? = nil, words: String? = nil) {
            self.text = text
            self.picks = picks
            self.many = many
            self.words = words
        }

        /// Whether any number of answers may be picked, not one.
        public var takesMany: Bool { many == true }

        /// `typed` as an answer in words, trimmed, when the question takes it: words, or a
        /// number where it asks for one. `nil` for nothing, or for what it does not take.
        public func inWords(_ typed: String) -> String? {
            let trimmed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let words, !trimmed.isEmpty else { return nil }
            switch words {
            case "number": return Double(trimmed).map { $0.isFinite } == true ? trimmed : nil
            case "whole": return Int(trimmed) != nil ? trimmed : nil
            default: return trimmed
            }
        }
    }

    public struct Pick: Codable, Equatable, Sendable {
        public var name: String
        public var about: String?
        public init(name: String, about: String? = nil) {
            self.name = name
            self.about = about
        }
    }

    /// How the person answers: one choice, or an answer to each question.
    public enum Given: Equatable, Sendable {
        /// The choice at this place among `choices`.
        case choice(Int)
        case answers([Answer])
    }

    /// The answer to one question: the answers picked, by their places among those it offers,
    /// and the person's own words. Neither passes it over.
    public struct Answer: Equatable, Sendable {
        public var picks: [Int]
        public var words: String?
        public init(picks: [Int] = [], words: String? = nil) {
            self.picks = picks
            self.words = words
        }
    }

    /// The offer a computer from before makes, as this device shows it: a grant for this once
    /// when it may be given here, then a rejection.
    public init(review: Review) {
        let allow = review.allow ? [Choice(name: "Allow once")] : []
        self.init(
            token: review.token, title: review.title, detail: review.detail,
            choices: allow + [Choice(name: "Reject")])
    }
}

/// The computer's skin for one of the phone's looks (ADR-0027): the colours it draws a session's
/// states and its accent in, each `#rrggbb`, and the rest of the theme from a computer that sends
/// it whole.
public struct Look: Codable, Equatable, Sendable {
    public var accent: String
    public var needsYou: String
    public var finished: String
    public var working: String
    public var idle: String
    public var dress: Dress?

    public init(
        accent: String, needsYou: String, finished: String, working: String, idle: String,
        dress: Dress? = nil
    ) {
        self.accent = accent
        self.needsYou = needsYou
        self.finished = finished
        self.working = working
        self.idle = idle
        self.dress = dress
    }
}

/// A theme in one of the phone's looks. Its files are named by what they hold (`Ask.art`).
public struct Dress: Codable, Equatable, Sendable {
    /// Every colour by its name, `#rrggbbaa`, as a widget's page has it on the computer.
    public var colors: [String: String]
    public var picture: Pictured?
    /// The face of headings.
    public var heading: String?

    public init(colors: [String: String], picture: Pictured? = nil, heading: String? = nil) {
        self.colors = colors
        self.picture = picture
        self.heading = heading
    }
}

/// A theme's painting and the scene in it.
public struct Pictured: Codable, Equatable, Sendable {
    public var picture: String
    /// How near each spot of it is.
    public var depth: String?
    /// The same place by night, while the day passes into it.
    public var night: String?
    /// The glass where the picture makes it worst for text, `#rrggbb`.
    public var worst: String
    /// The numbers the scene's shader reads. The first eight are the phone's own to fill in.
    public var scene: [Float]
    /// How the glass blurs; none from a computer whose glass is always as frosted as it gets.
    public var blur: Blur?

    /// The blur of the painting behind glass, as the scene's shader reads it.
    public struct Blur: Codable, Equatable, Sendable {
        /// How small a copy of the painting it is drawn from: 0 is the painting itself.
        public var level: Float
        /// How many times smaller than the window it is drawn.
        public var shrinks: Int

        public init(level: Float, shrinks: Int) {
            self.level = level
            self.shrinks = shrinks
        }
    }

    public init(
        picture: String, depth: String? = nil, night: String? = nil, worst: String, scene: [Float],
        blur: Blur? = nil
    ) {
        self.picture = picture
        self.depth = depth
        self.night = night
        self.worst = worst
        self.scene = scene
        self.blur = blur
    }
}

/// The computer's skin for both of the phone's looks.
public struct Looks: Codable, Equatable, Sendable {
    public var light: Look
    public var dark: Look
    /// The one to keep to, `light` or `dark`, when the person chose it on the computer or left it
    /// to the sun there; `nil` leaves it to the phone.
    public var mode: String?
    /// Whether the person lets themes move.
    public var moves: Bool
    /// The scenes' shader.
    public var shader: String?

    public init(
        light: Look, dark: Look, mode: String? = nil, moves: Bool = true, shader: String? = nil
    ) {
        self.light = light
        self.dark = dark
        self.mode = mode
        self.moves = moves
        self.shader = shader
    }

    /// The names of the files the two are drawn with, each once: what is small first, so the
    /// paintings are all that is waited for.
    public var art: [String] {
        let dresses = [light, dark].compactMap(\.dress)
        let pictures = dresses.compactMap(\.picture)
        let named =
            [shader] + dresses.map(\.heading) + pictures.map(\.depth) + pictures.map(\.picture)
            + pictures.map(\.night)
        var once = Set<String>()
        return named.compactMap { $0 }.filter { once.insert($0).inserted }
    }
}

/// One running session.
public struct Session: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var folder: String
    public var doing: String
    public var agent: String
    /// What the session asks the person, from a computer that says; absent when it asks nothing.
    public var question: String?
    public var activity: Activity
    /// What kind of thing it asks: `permission`, `question`, `notice` or `password`, from a
    /// computer that says; absent when it asks nothing.
    public var asks: String?
    public var bridge: String?
    /// A request for leave as a computer from before offers it.
    public var review: Review?
    /// What its agent asks, with every way to answer it, from a computer that lists them.
    public var asked: Asked?

    /// What the session's agent asks, as this device answers it: every choice and question
    /// where the computer lists them, else the one grant or rejection a computer from before
    /// offers.
    public var asking: Asked? { asked ?? review.map(Asked.init(review:)) }

    /// Whether a tap of Enter or Escape answers what the session asks, as for a terminal
    /// program's question. Never for a password, where Enter would send an empty line and
    /// Escape is a letter of it, nor for an agent the computer's bridge runs.
    public var answersWithKeys: Bool { activity == .needsYou && bridge == nil && asks != "password" }

    /// Whether the session waits for a password, which is typed, not shown.
    public var asksPassword: Bool { activity == .needsYou && asks == "password" }
}

/// One file or folder in a listed folder.
public struct Item: Codable, Hashable, Identifiable, Sendable {
    public var id: String
    public var name: String
    /// `folder`, `page`, `terminal`, `image`, `video`, `audio` or `file`.
    public var kind: String
    /// A file's size in bytes; absent for a folder.
    public var size: Int?
    /// A file's extension without the dot; absent for a folder or a bare name.
    public var fileExtension: String?
    /// When a file was last written, in milliseconds since 1970; absent for a folder, and
    /// from a computer that does not say.
    public var changed: Int?

    public init(
        id: String, name: String, kind: String, size: Int?, fileExtension: String? = nil,
        changed: Int? = nil
    ) {
        self.id = id
        self.name = name
        self.kind = kind
        self.size = size
        self.fileExtension = fileExtension
        self.changed = changed
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, kind, size, changed
        case fileExtension = "extension"
    }

    /// The file as the listing last saw it, for a write that must not write over a newer one.
    public var stamp: Stamp? {
        guard let size, let changed else { return nil }
        return Stamp(size: size, changed: changed)
    }

    public var isFolder: Bool { kind == "folder" }

    /// The file's name on disk: the computer shows a page and a terminal without their
    /// extension.
    public var fileName: String {
        switch kind {
        case "page": name + ".md"
        case "terminal": name + ".nterm"
        default: name
        }
    }
}

/// How an HTML file runs as a live page, as the computer says: the web view here loads `entry`,
/// runs `scripts` first in every frame, compiles `rules` and refuses what they block, navigates
/// only to `schemes`, follows `web`, and passes every request for the entry's scheme to the
/// computer, which answers it as it answers its own web views. `told` is what it runs in the
/// page when the computer says a database the page asked changed. The rules are all the
/// computer's: this device holds none.
public struct LivePage: Decodable, Hashable, Sendable {
    /// The page's name on the computer.
    public var live: String
    public var entry: String
    public var scripts: [String]
    public var rules: Rules
    public var schemes: [String]
    public var web: Web
    public var told: String

    /// A block list in WebKit's content rule format, and the name its compiled copy is kept under.
    public struct Rules: Decodable, Hashable, Sendable {
        public var name: String
        public var list: String
    }

    /// What the page may do without the person: play video or sound, open windows, take the
    /// whole screen, send media to another device.
    public struct Web: Decodable, Hashable, Sendable {
        public var video: Bool
        public var sound: Bool
        public var windows: Bool
        public var fullscreen: Bool
        public var airplay: Bool
    }
}

/// A page pinned to the computer's Home (docs/phone-link.md, `drive-look`): its file by its path
/// there, and its place on Home's grid, which is 48 cells across and 32 down.
public struct PinnedPage: Codable, Equatable, Identifiable, Sendable {
    public var path: String
    public var cells: Cells
    /// What it stands on, when the person chose that: `glass`, `solid`, `none` or any CSS
    /// background (docs/widgets.md).
    public var background: String?

    /// The page of Home it is on, its top left cell there, and how many it has across and down.
    public struct Cells: Codable, Equatable, Sendable {
        public var page: Int
        public var x: Int
        public var y: Int
        public var width: Int
        public var height: Int

        public init(page: Int = 0, x: Int = 0, y: Int = 0, width: Int, height: Int) {
            self.page = page
            self.x = x
            self.y = y
            self.width = width
            self.height = height
        }
    }

    public init(path: String, cells: Cells, background: String? = nil) {
        self.path = path
        self.cells = cells
        self.background = background
    }

    private enum Key: CodingKey { case path, cells, background }

    public init(from decoder: Decoder) throws {
        let page = try decoder.container(keyedBy: Key.self)
        let path = try page.decode(String.self, forKey: .path)
        // Northroom 1.16.0 on Windows writes `\` between names here, and `/` in all else it says.
        let isWindows = path.prefixMatch(of: #/[A-Za-z]:\\/#) != nil
        self.path = isWindows ? path.replacingOccurrences(of: "\\", with: "/") : path
        cells = try page.decode(Cells.self, forKey: .cells)
        background = try page.decodeIfPresent(String.self, forKey: .background)
    }

    /// A file is pinned once.
    public var id: String { path }
}

/// A piece of the answer to a request of a live page: with `status` and `headers` when it is the
/// first, then bytes of the body from `from`, and the whole body's `size`.
public struct Fetched: Equatable, Sendable {
    public var request: Int
    public var status: Int?
    public var headers: [String: String]
    public var from: Int
    public var size: Int
    public var data: Data

    public init(
        request: Int, status: Int?, headers: [String: String] = [:], from: Int, size: Int, data: Data
    ) {
        self.request = request
        self.status = status
        self.headers = headers
        self.from = from
        self.size = size
        self.data = data
    }
}

/// One sheet of a table without its rows.
public struct SheetHead: Decodable, Equatable, Sendable {
    public var name: String
    /// Each column's header.
    public var columns: [String]
    /// Each column's width in points, as the computer shows it.
    public var widths: [Double]
    /// How many rows the sheet has.
    public var rows: Int
    /// Where the sheet's charts stand over its cells, in the order they are drawn.
    public var charts: [ChartPlace]?

    public init(
        name: String, columns: [String], widths: [Double], rows: Int, charts: [ChartPlace]? = nil
    ) {
        self.name = name
        self.columns = columns
        self.widths = widths
        self.rows = rows
        self.charts = charts
    }
}

/// One cell of a table as it is shown.
public struct TableCell: Decodable, Equatable, Sendable {
    public var text: String
    /// `center` or `end`; absent for a cell at the start of its column.
    public var align: String?
    public var bold: Bool?

    public init(text: String, align: String? = nil, bold: Bool? = nil) {
        self.text = text
        self.align = align
        self.bold = bold
    }
}

/// One thing a page draws, in points from the page's top left. Which fields it has depends on
/// `mark`: `fill`, `outline`, `picture`, `words` or `figure`.
public struct Mark: Decodable, Equatable, Sendable {
    public var mark: String
    /// Left, top, width and height.
    public var frame: [Double]?
    /// `box`, `rounded`, `oval`, `line` or `rising-line`.
    public var form: String?
    public var radius: Double?
    /// `#rrggbbaa`.
    public var colour: String?
    /// An outline's thickness.
    public var width: Double?
    public var picture: Int?
    /// The share cut from a picture's left, top, right and bottom.
    public var crop: [Double]?
    public var text: String?
    public var x: Double?
    public var top: Double?
    public var height: Double?
    public var size: Double?
    public var weight: Double?
    public var mono: Bool?
    public var slanted: Bool?
    /// The size of the text whose baseline the line shares.
    public var lineSize: Double?
    /// A figure's path, as SVG writes one.
    public var path: String?
    /// The run of the file's text these words are of, when it can be typed over.
    public var run: String?

    private enum CodingKeys: String, CodingKey {
        case mark, frame, form, radius, colour, width, picture, crop, text, x, top, height, size
        case weight, mono, slanted, path, run
        case lineSize = "line_size"
    }
}

/// Text in one look, starting at `column`.
public struct Run: Codable, Equatable, Sendable {
    public var column: Int
    public var text: String
    public var ink: String?
    public var ground: String?
    public var bold: Bool?
    public var italic: Bool?
    public var dim: Bool?
    public var underline: Bool?
    public var strikeout: Bool?
}

/// What a watched terminal shows.
public struct Screen: Codable, Equatable, Sendable {
    public var columns: Int
    public var lines: Int
    public var ink: String
    public var ground: String
    public var rows: [[Run]]
    /// The cursor's line and column, when shown.
    public var cursor: [Int]?
}

/// One part of what was said in a session, in the order it happened. `part` is `you` (what
/// the person asked), `said` (what the agent answered, as Markdown), `did` (what it did
/// between, a step a line) or `agents` (the agents it started together, a row each). A part of
/// a kind this version does not know reads as nothing said.
public struct Part: Decodable, Equatable, Sendable {
    public var part: String
    public var text: String?
    public var steps: [String]?
    public var agents: [Sub]?
    /// What the agent said's code blocks in their colours, each by its source, when this device
    /// said what it draws code on.
    public var code: [SaidCode]?
    /// What the person asked without the names of the `pictures`, which `text` has among its words.
    public var words: String?
    /// The pictures the person sent with it.
    public var pictures: [SentPicture]?

    public init(
        part: String, text: String? = nil, steps: [String]? = nil, agents: [Sub]? = nil,
        code: [SaidCode]? = nil, words: String? = nil, pictures: [SentPicture]? = nil
    ) {
        self.part = part
        self.text = text
        self.steps = steps
        self.agents = agents
        self.code = code
        self.words = words
        self.pictures = pictures
    }
}

/// A picture the person sent: the path it is read by, whole, or small as its picture 0; what its
/// file was called; and its size in pixels.
public struct SentPicture: Decodable, Equatable, Sendable {
    public var file: String
    public var name: String
    public var width: Int
    public var height: Int

    public init(file: String, name: String, width: Int, height: Int) {
        self.file = file
        self.name = name
        self.width = width
        self.height = height
    }
}

/// One agent an agent started, as its row says: what it is called and what kind it is, how it
/// stands (`working`, `needs-you`, `finished`, `stopped`, `failed` or `unknown`), how many steps
/// it took and the last (in the words its agent gave for what the step is for), how many files
/// it changed, and when it last began and ended, in milliseconds since 1970, when the computer
/// knows (ADR-0026).
public struct Sub: Decodable, Equatable, Sendable {
    public var id: String
    public var title: String
    public var about: String
    public var state: String
    public var steps: Int
    public var last: String
    public var files: Int
    public var began: Int?
    public var ended: Int?

    public init(
        id: String, title: String, about: String = "", state: String, steps: Int = 0,
        last: String = "", files: Int = 0, began: Int? = nil, ended: Int? = nil
    ) {
        self.id = id
        self.title = title
        self.about = about
        self.state = state
        self.steps = steps
        self.last = last
        self.files = files
        self.began = began
        self.ended = ended
    }
}

/// What has come of one session's history: the parts numbered `from` on, of the `total` the
/// computer holds. The computer sends a window at a time; each is joined to what is here.
public struct Conversation: Equatable, Sendable {
    public private(set) var conversation: String
    public private(set) var from: Int
    public private(set) var total: Int
    public private(set) var parts: [Part]

    public init(conversation: String, from: Int, total: Int, parts: [Part]) {
        self.conversation = conversation
        self.from = from
        self.total = total
        self.parts = parts
    }

    /// The number after the last part here.
    public var end: Int { from + parts.count }

    /// Joins a window the computer sent. One that ends where these begin goes before them;
    /// one that begins among these or at their end takes the place of what it covers, since
    /// the newest part may have grown; any other takes the place of everything, and so does
    /// any window of another conversation or of a history shorter than these.
    public mutating func take(conversation: String, from: Int, total: Int, parts came: [Part]) {
        defer { self.total = total }
        guard conversation == self.conversation, total >= end else {
            self = Conversation(conversation: conversation, from: from, total: total, parts: came)
            return
        }
        if from + came.count == self.from {
            parts = came + parts
            self.from = from
        } else if from >= self.from, from <= end {
            parts = Array(parts.prefix(from - self.from)) + came
        } else {
            self = Conversation(conversation: conversation, from: from, total: total, parts: came)
        }
    }
}

/// What the computer tells this device.
public enum Tell: Equatable, Sendable {
    /// `can` lists the messages the computer takes beyond the first set.
    case welcome(host: String, can: [String] = [])
    /// `why` is `not-paired`, `taken-out`, `wrong-code` or `not-understood`. `when` the person took
    /// this device out, in milliseconds since 1970, from a computer that says so.
    case refused(why: String, when: UInt64? = nil)
    /// The person's devices, as that computer knows them.
    case set(DeviceSet)
    case sessions([Session])
    /// The computer's skin, for the phone's light and dark looks.
    case look(Looks)
    case receipt(token: String, ok: Bool, value: String?)
    case screen(session: String, Screen)
    case gone(session: String)
    /// The session a `start` made.
    case started(session: String)
    /// What is in `folder`, or at the top of the drive for `nil`.
    case folder(folder: String?, name: String, items: [Item])
    /// The folder a `list` named is not in the drive.
    case noFolder(folder: String?)
    /// Bytes of `file`, or of the picture numbered `picture` on its pages, from byte `from`,
    /// and the whole's `size`.
    case bytes(file: String, picture: Int? = nil, from: Int, size: Int, Data)
    /// What a `read` named can't be read.
    case noFile(file: String, picture: Int? = nil)
    /// `file` is shown as `count` pages, each `width` × `height` points.
    case pages(file: String, width: Double, height: Double, count: Int)
    /// What page `page` of `file` draws, back to front, laid out `width` points wide.
    /// `fields` are the fields of a PDF's form on the page.
    case marks(file: String, page: Int, width: Double, [Mark], fields: [FormField] = [])
    /// `file` is not shown as pages.
    case noPages(file: String)
    /// `file` is shown as these sheets.
    case table(file: String, [SheetHead])
    /// Rows of sheet `sheet` of `file` from row `from`, each its cells by column.
    case rows(file: String, sheet: Int, from: Int, [[TableCell?]])
    /// `file` is not shown as a table.
    case noTable(file: String)
    /// What a cell is typed over, or `why` it takes no change.
    case cell(file: String, at: CellAt, text: String?, why: String?)
    /// What a run says as it is typed over; `nil` when it takes no change.
    case run(file: String, run: String, text: String?)
    /// The text `file` holds though it is not text, and whether it is labelled lines.
    case held(file: String, text: String?, labelled: Bool)
    /// `file` took the change asked for.
    case changed(file: String)
    /// `file` did not take the change: `why` is `value`, `formula`, `formula-cell`,
    /// `same-length`, `no-room` or `too-large`.
    case unchanged(file: String, why: String)
    /// `file` took every piece of a write, and is this now.
    case written(file: String, Stamp)
    /// `file` was not as a write said it was, and is kept as it is, which is this.
    case kept(file: String, Stamp)
    /// Parts of what was said in `session`, oldest first, from part `from` of the `total` its
    /// history holds now, and the conversation they are of. How its agent's voice stands comes
    /// with the first a `hear` is answered with, and then when that changed.
    case history(
        session: String, conversation: String, from: Int, total: Int, [Part], voice: AgentVoice? = nil)
    /// `session` has no history that can be read: its terminal is what there is to show.
    case noHistory(session: String)
    /// The pages pinned to the computer's Home, in the order it keeps them.
    case home([PinnedPage])
    /// A part of what `folder`, one a `folders` named, holds now: with those before it, once no
    /// `more` come, what `Listed.all(in:)` reads. `at` is the folder's path from the root.
    case listing(folder: String, at: String, part: String, more: Bool)
    /// `file` runs as this live page.
    case live(file: String, LivePage)
    /// `file` runs as no live page: it is no HTML file of the drive.
    case noLive(file: String)
    /// A piece of the answer to a request of live page `live`.
    case fetched(live: String, Fetched)
    /// Something live page `live` read changed: with `reload` a file, so the page loads again;
    /// otherwise a database it asked, so its `told` is run.
    case liveChanged(live: String, reload: Bool)
    /// The page (Markdown) `file` as blocks.
    case blocks(file: String, PageBlocks)
    /// Someone else changed the page `file`, which this device has open. Only from a computer whose
    /// `can` lists `blocks-changed`.
    case blocksChanged(file: String)
    /// `file` is no page of the drive that may be typed in.
    case noBlocks(file: String)
    /// `file`'s text in its colours, as it was `units` UTF-16 units long when it was read.
    case colours(file: String, units: Int, CodeColours)
    /// `file` is no text the computer colours.
    case noColours(file: String)
    /// What chart `chart` of sheet `sheet` of `file` draws laid out `width` × `height` points.
    case chart(file: String, sheet: Int, chart: Int, width: Double, height: Double, [ChartMark])
    /// The sheet has no such chart.
    case noChart(file: String, sheet: Int, chart: Int)
    /// The diagram asked for as `token`, drawn.
    case diagram(token: String, Sketches)
    /// The diagram asked for as `token` cannot be drawn, and why, in one line.
    case noDiagram(token: String, why: String)
    /// `file` is a 3D model: its still, a PNG, once drawn; `drawing` while it is drawn; with
    /// neither, it cannot be drawn.
    case model(file: String, still: Data?, drawing: Bool)
    /// `file` is no 3D model.
    case noModel(file: String)
    /// Bytes of the 3D model `file` made ready to draw, from byte `from`, and the whole's `size`.
    case scene(file: String, from: Int, size: Int, Data)
    /// Bytes of the theme's file `name` from byte `from`, and the whole's `size`.
    case art(name: String, from: Int, size: Int, Data)
    /// The theme in use has no file of this name.
    case noArt(name: String)
    /// `file` is no 3D model, or cannot be drawn.
    case noScene(file: String)

    /// A message's type alone, to read one whose fields are read apart.
    private struct Kind: Decodable {
        var type: String
    }

    /// A chart's marks, or that there is no such chart: `chart` names a number here.
    private struct Charted: Decodable {
        var file: String
        var sheet: Int
        var chart: Int
        var width: Double?
        var height: Double?
        var marks: [ChartMark]?
    }

    private struct Wire: Decodable {
        var type: String
        var file: String?
        var from: Int?
        var size: Int?
        var data: String?
        var picture: Int?
        var page: Int?
        var count: Int?
        var width: Double?
        var height: Double?
        var marks: [Mark]?
        var sheets: [SheetHead]?
        var sheet: Int?
        var rows: [[TableCell?]]?
        var folder: String?
        var at: String?
        var more: Bool?
        var name: String?
        var items: [Item]?
        var host: String?
        var why: String?
        var when: UInt64?
        var token: String?
        var ok: Bool?
        var value: String?
        var sessions: [Session]?
        var session: String?
        var screen: Screen?
        var can: [String]?
        var fields: [FormField]?
        var row: Int?
        var column: Int?
        var text: String?
        var run: String?
        var labelled: Bool?
        var changed: Int?
        var conversation: String?
        var total: Int?
        var parts: [Part]?
        var voice: AgentVoice?
        var live: String?
        var request: Int?
        var status: Int?
        var headers: [String: String]?
        var reload: Bool?
        var light: Look?
        var dark: Look?
        var mode: String?
        var moves: Bool?
        var shader: String?
        var still: String?
        var drawing: Bool?
    }

    /// How the computer's drive looks, as far as this device shows it.
    private struct DriveLook: Decodable {
        var widgets: Home

        struct Home: Decodable {
            var pages: [PinnedPage]
        }
    }

    /// Reads one message. `nil` for a type this version does not know, which is skipped.
    public init?(_ data: Data) {
        let kind = (try? JSONDecoder().decode(Kind.self, from: data))?.type
        // A chart's marks are read apart from a page's.
        if kind == "chart" || kind == "no-chart" {
            guard let charted = try? JSONDecoder().decode(Charted.self, from: data) else {
                return nil
            }
            self =
                kind == "chart"
                ? .chart(
                    file: charted.file, sheet: charted.sheet, chart: charted.chart,
                    width: charted.width ?? 0, height: charted.height ?? 0, charted.marks ?? [])
                : .noChart(file: charted.file, sheet: charted.sheet, chart: charted.chart)
            return
        }
        if kind == "diagram" || kind == "no-diagram" {
            guard let drawn = try? JSONDecoder().decode(DiagramWire.self, from: data) else { return nil }
            self = drawn.tell
            return
        }
        if kind == "set" {
            guard let devices = try? JSONDecoder().decode(DeviceSet.self, from: data) else { return nil }
            self = .set(devices)
            return
        }
        // A file's colours name `light` and `dark` as runs, where a look names them as a skin.
        if kind == "colours" {
            guard let coloured = try? JSONDecoder().decode(ColoursWire.self, from: data) else {
                return nil
            }
            self = .colours(
                file: coloured.file, units: coloured.units,
                CodeColours(light: coloured.light, dark: coloured.dark))
            return
        }
        guard let wire = try? JSONDecoder().decode(Wire.self, from: data) else { return nil }
        switch (wire.type, wire.session, wire.screen) {
        case ("welcome", _, _): self = .welcome(host: wire.host ?? "", can: wire.can ?? [])
        case ("refused", _, _): self = .refused(why: wire.why ?? "", when: wire.when)
        case ("receipt", _, _):
            guard let token = wire.token, let ok = wire.ok else { return nil }
            self = .receipt(token: token, ok: ok, value: wire.value)
        case ("sessions", _, _): self = .sessions(wire.sessions ?? [])
        case ("look", _, _):
            guard let light = wire.light, let dark = wire.dark else { return nil }
            self = .look(
                Looks(
                    light: light, dark: dark, mode: wire.mode, moves: wire.moves ?? false,
                    shader: wire.shader))
        case ("art", _, _):
            guard let name = wire.name, let data = Data(base64Encoded: wire.data ?? "") else {
                return nil
            }
            self = .art(name: name, from: wire.from ?? 0, size: wire.size ?? 0, data)
        case ("no-art", _, _):
            guard let name = wire.name else { return nil }
            self = .noArt(name: name)
        case ("screen", let session?, let screen?): self = .screen(session: session, screen)
        case ("gone", let session?, _): self = .gone(session: session)
        case ("started", let session?, _): self = .started(session: session)
        case ("folder", _, _):
            self = .folder(folder: wire.folder, name: wire.name ?? "", items: wire.items ?? [])
        case ("no-folder", _, _): self = .noFolder(folder: wire.folder)
        case ("bytes", _, _):
            guard let file = wire.file, let data = Data(base64Encoded: wire.data ?? "") else {
                return nil
            }
            self = .bytes(
                file: file, picture: wire.picture, from: wire.from ?? 0, size: wire.size ?? 0, data)
        case ("no-file", _, _):
            guard let file = wire.file else { return nil }
            self = .noFile(file: file, picture: wire.picture)
        case ("pages", _, _):
            guard let file = wire.file, let width = wire.width, let height = wire.height else {
                return nil
            }
            self = .pages(file: file, width: width, height: height, count: wire.count ?? 0)
        case ("marks", _, _):
            guard let file = wire.file, let page = wire.page else { return nil }
            self = .marks(
                file: file, page: page, width: wire.width ?? 0, wire.marks ?? [],
                fields: wire.fields ?? [])
        case ("no-pages", _, _):
            guard let file = wire.file else { return nil }
            self = .noPages(file: file)
        case ("table", _, _):
            guard let file = wire.file else { return nil }
            self = .table(file: file, wire.sheets ?? [])
        case ("rows", _, _):
            guard let file = wire.file, let sheet = wire.sheet else { return nil }
            self = .rows(file: file, sheet: sheet, from: wire.from ?? 0, wire.rows ?? [])
        case ("no-table", _, _):
            guard let file = wire.file else { return nil }
            self = .noTable(file: file)
        case ("history", let session?, _):
            self = .history(
                session: session, conversation: wire.conversation ?? "", from: wire.from ?? 0,
                total: wire.total ?? 0, wire.parts ?? [], voice: wire.voice)
        case ("no-history", let session?, _): self = .noHistory(session: session)
        case ("listing", _, _):
            guard let folder = wire.folder, let at = wire.at, let part = wire.data else { return nil }
            self = .listing(folder: folder, at: at, part: part, more: wire.more ?? false)
        case ("drive-look", _, _):
            guard let look = try? JSONDecoder().decode(DriveLook.self, from: data) else { return nil }
            self = .home(look.widgets.pages)
        case ("live", _, _):
            guard let file = wire.file, let page = try? JSONDecoder().decode(LivePage.self, from: data)
            else { return nil }
            self = .live(file: file, page)
        case ("no-live", _, _):
            guard let file = wire.file else { return nil }
            self = .noLive(file: file)
        case ("fetched", _, _):
            guard let live = wire.live, let request = wire.request,
                let bytes = Data(base64Encoded: wire.data ?? "")
            else { return nil }
            self = .fetched(
                live: live,
                Fetched(
                    request: request, status: wire.status, headers: wire.headers ?? [:],
                    from: wire.from ?? 0, size: wire.size ?? 0, data: bytes))
        case ("live-changed", _, _):
            guard let live = wire.live else { return nil }
            self = .liveChanged(live: live, reload: wire.reload ?? false)
        case ("blocks", _, _):
            guard let file = wire.file, let page = PageBlocks(data) else { return nil }
            self = .blocks(file: file, page)
        case ("blocks-changed", _, _):
            guard let file = wire.file else { return nil }
            self = .blocksChanged(file: file)
        case ("no-blocks", _, _):
            guard let file = wire.file else { return nil }
            self = .noBlocks(file: file)
        case ("model", _, _):
            guard let file = wire.file else { return nil }
            self = .model(
                file: file, still: wire.still.flatMap { Data(base64Encoded: $0) },
                drawing: wire.drawing ?? false)
        case ("no-model", _, _):
            guard let file = wire.file else { return nil }
            self = .noModel(file: file)
        case ("scene", _, _):
            guard let file = wire.file, let data = Data(base64Encoded: wire.data ?? "") else {
                return nil
            }
            self = .scene(file: file, from: wire.from ?? 0, size: wire.size ?? 0, data)
        case ("no-scene", _, _):
            guard let file = wire.file else { return nil }
            self = .noScene(file: file)
        case ("no-colours", _, _):
            guard let file = wire.file else { return nil }
            self = .noColours(file: file)
        default:
            guard let change = Tell.change(wire) else { return nil }
            self = change
        }
    }

    /// Reads the messages about changing a file.
    private static func change(_ wire: Wire) -> Tell? {
        guard let file = wire.file else { return nil }
        switch wire.type {
        case "cell":
            guard let sheet = wire.sheet, let row = wire.row, let column = wire.column else {
                return nil
            }
            let at = CellAt(sheet: sheet, row: row, column: column)
            return .cell(file: file, at: at, text: wire.text, why: wire.why)
        case "run":
            guard let run = wire.run else { return nil }
            return .run(file: file, run: run, text: wire.text)
        case "held": return .held(file: file, text: wire.text, labelled: wire.labelled ?? false)
        case "changed": return .changed(file: file)
        case "unchanged": return .unchanged(file: file, why: wire.why ?? "value")
        case "written", "kept":
            let stamp = Stamp(size: wire.size ?? 0, changed: wire.changed ?? 0)
            return wire.type == "written" ? .written(file: file, stamp) : .kept(file: file, stamp)
        default: return nil
        }
    }
}
