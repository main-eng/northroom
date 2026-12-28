// A device with no screen, for checking a running Northroom from a terminal:
//
//   swift run phone-link-check '<pairing link>'            pair, then list the sessions
//   swift run phone-link-check '<pairing link>' <keyfile>  keep this device's key in a file,
//                                                          so a second run reconnects by key
//
//   swift run phone-link-check '<pairing link>' <keyfile> <change>…
//                                                          then make changes to files, each
//                                                          one argument, its parts split by `|`:
//       cell|<path>|<sheet>|<row>|<column>[|<text>]   what a cell is typed over, or type over it
//       run|<path>|<page>|<words>[|<text>]            the run of the first words that hold
//                                                     <words>, or type over it
//       field|<path>|<page>|<field>[|<text>|on|off]   a page's fields, or fill one in
//       held|<path>[|<label>|<value>]                 the text a file holds, or change a line
//       turn|<path>                                   a quarter turn clockwise
//       scene|<path>|<file>                           a 3D model made ready to draw, kept in
//                                                     <file>, and the shader's functions
//       write|<path>|<text>                           the whole of a text file
//       history|<session>[|<count>[|<before>]]        what was said in the session numbered
//                                                     <session> in the list printed (from 0)
//       start                                         a new terminal, listed last
//       type|<session>|<text>                         type a line into that session
//       wait|<seconds>
//     A path is names from the top of the drive with `/` between, as the drive shows them.
//
// It prints what the computer says and exits 0 when it was let in.
import Foundation
import PhoneLink

let arguments = CommandLine.arguments
guard arguments.count >= 2, let invite = Invite(link: arguments[1]) else {
    print("usage: phone-link-check '<northroom://pair?… link>' [keyfile]")
    exit(2)
}

/// This device's key: the one kept in `path`, or a new one, kept there for next time.
func secret(at path: String?) -> (key: Data, known: Bool) {
    if let path, let kept = FileManager.default.contents(atPath: path), kept.count == 32 {
        return (kept, true)
    }
    let fresh = Link.newSecret()
    if let path {
        FileManager.default.createFile(atPath: path, contents: fresh, attributes: [.posixPermissions: 0o600])
    }
    return (fresh, false)
}

let (key, known) = secret(at: arguments.count > 2 ? arguments[2] : nil)
do {
    let link = try await Link(secret: key, computer: Computer(invite: invite))
    let host = try await link.greet(code: known ? nil : invite.code, deviceName: "phone-link-check")
    print(known ? "let in by key: \(host)" : "paired with: \(host)")
    var running: [Session] = []
    if case .sessions(let sessions) = try await link.next() {
        running = sessions
        print("sessions: \(sessions.count)")
        for session in sessions {
            print("  \(session.activity.rawValue)\t\(session.name)\t\(session.agent)")
        }
    }
    let can = await link.can
    print("can: \(can.sorted().joined(separator: " "))")
    for change in arguments.dropFirst(3) {
        let parts = change.components(separatedBy: "|")
        print("> \(change)")
        if parts[0] == "history" {
            print(try await said(parts, in: running, on: link))
        } else if parts[0] == "start" {
            try await link.ask(.start)
            let started: String = try await answer(on: link) { tell in
                if case .sessions(let sessions) = tell { running = sessions }
                if case .started(let session) = tell { return session }
                return nil
            }
            // The one started is listed last here, whatever the computer's order.
            running = running.filter { $0.id != started } + running.filter { $0.id == started }
            print("  started session \(running.count - 1)")
        } else if parts[0] == "type", parts.count == 3, let number = Int(parts[1]),
            running.indices.contains(number)
        {
            try await link.ask(.type(session: running[number].id, text: parts[2]))
            try await Task.sleep(for: .milliseconds(200))
            try await link.ask(.press(session: running[number].id, key: .enter))
            print("  typed")
        } else if parts[0] == "wait", parts.count == 2, let seconds = Double(parts[1]) {
            try await Task.sleep(for: .seconds(seconds))
        } else {
            print("  \(try await made(parts, on: link))")
        }
    }
    await link.close()
} catch {
    print("turned away: \(error)")
    exit(1)
}

/// The computer's next message that `wanted` reads something from.
func answer<T>(on link: Link, _ wanted: (Tell) -> T?) async throws -> T {
    while true {
        if let found = wanted(try await link.next()) { return found }
    }
}

/// What was said in the session a `history` form names, a part a line.
func said(_ parts: [String], in running: [Session], on link: Link) async throws -> String {
    let numbers = parts.dropFirst().map { Int($0) }
    guard let number = numbers.first ?? nil, running.indices.contains(number) else {
        return "  no such session"
    }
    let count = numbers.count > 1 ? numbers[1] ?? 40 : 40
    let before = numbers.count > 2 ? numbers[2] : nil
    try await link.ask(.history(session: running[number].id, before: before, count: count))
    return try await answer(on: link) { tell in
        switch tell {
        case .history(_, let conversation, let from, let total, let came, _):
            let lines = came.map { part in
                let words = part.text ?? (part.steps ?? []).joined(separator: "; ")
                let line = words.split(whereSeparator: \.isNewline).joined(separator: " ")
                return "  \(part.part)\t\(line.prefix(110))"
            }
            let head = "  conversation \(conversation): parts \(from) to \(from + came.count) of \(total)"
            return ([head] + lines).joined(separator: "\n")
        case .noHistory: return "  no history"
        default: return nil
        }
    }
}

/// The file at `path`, names from the top of the drive.
func item(at path: String, on link: Link) async throws -> Item? {
    var folder: String?
    var found: Item?
    for name in path.split(separator: "/").map(String.init) {
        try await link.ask(.list(folder: folder))
        let items: [Item] = try await answer(on: link) { tell in
            switch tell {
            case .folder(_, _, let items): items
            case .noFolder: []
            default: nil
            }
        }
        guard let next = items.first(where: { $0.name == name }) else { return nil }
        found = next
        folder = next.id
    }
    return found
}

/// Whether the file took the change just asked for, in words.
func took(_ file: String, on link: Link) async throws -> String {
    try await answer(on: link) { tell in
        switch tell {
        case .changed(file): "changed"
        case .unchanged(file, let why): "unchanged: \(why)"
        default: nil
        }
    }
}

/// Reads the 3D model `file` made ready to draw into the file at `path`, and says what it holds.
func scene(of file: String, into path: String, on link: Link) async throws -> String {
    var bytes = Data()
    while true {
        try await link.ask(.scene(file: file, from: bytes.count, length: 1024 * 1024))
        let piece: (Int, Data)? = try await answer(on: link) { tell in
            switch tell {
            case .scene(file, _, let size, let data): (size, data)
            case .noScene(file): (-1, Data())
            default: nil
            }
        }
        guard let (size, data) = piece, size >= 0 else { return "no scene" }
        bytes.append(data)
        if data.isEmpty || bytes.count >= size { break }
    }
    FileManager.default.createFile(atPath: path, contents: bytes)
    guard let scene = ModelScene(bytes) else { return "\(bytes.count) bytes, no scene" }
    return "\(bytes.count) bytes: \(scene.parts.count) parts, \(scene.textures.count) textures, "
        + "shader \(scene.shader.vertex) and \(scene.shader.fragment)"
}

/// Makes the change `parts` describe and says what the computer answered.
func made(_ parts: [String], on link: Link) async throws -> String {
    guard parts.count >= 2, let file = try await item(at: parts[1], on: link) else {
        return "no such file"
    }
    let numbers = parts.dropFirst(2).map { Int($0) }
    switch (parts[0], parts.count) {
    case ("cell", 5...6):
        guard let sheet = numbers[0], let row = numbers[1], let column = numbers[2] else { break }
        let at = CellAt(sheet: sheet, row: row, column: column)
        if parts.count == 6 {
            try await link.ask(.setCell(file: file.id, at: at, text: parts[5]))
            let answered = try await took(file.id, on: link)
            return "\(answered); \(try await cell(at, of: file.id, on: link))"
        }
        return try await cell(at, of: file.id, on: link)
    case ("run", 4...5):
        guard let page = numbers[0] else { break }
        let drawn = try await marks(of: file.id, page: page, on: link).0
        let holds = drawn.first {
            $0.run != nil && (parts[3].isEmpty || ($0.text ?? "").contains(parts[3]))
        }
        guard let run = holds?.run else { return "no words that can be typed over hold that" }
        if parts.count == 5 {
            try await link.ask(.setRun(file: file.id, run: run, text: parts[4]))
            let answered = try await took(file.id, on: link)
            let shown = try await marks(of: file.id, page: page, on: link).0
            let now = shown.compactMap(\.text).joined(separator: " ")
            return "\(answered); the page \(now.contains(parts[4]) ? "shows" : "does not show") it"
        }
        try await link.ask(.run(file: file.id, run: run))
        return try await answer(on: link) { tell in
            if case .run(file.id, run, let text) = tell { "\(run) says: \(text ?? "(no change)")" } else { nil }
        }
    case ("field", 4...5):
        guard let page = numbers[0], let field = numbers[1] else { break }
        if parts.count == 5 {
            let tick = ["on": true, "off": false][parts[4]]
            try await link.ask(
                .setField(
                    file: file.id, page: page, field: field, text: tick == nil ? parts[4] : nil,
                    checked: tick))
            let answered = try await took(file.id, on: link)
            return "\(answered); \(try await fields(of: file.id, page: page, on: link))"
        }
        return try await fields(of: file.id, page: page, on: link)
    case ("held", 2), ("held", 4):
        let text = try await held(of: file.id, on: link)
        guard parts.count == 4, let text else { return text ?? "holds no text" }
        var details = Detail.details(of: text) ?? []
        guard let index = details.firstIndex(where: { $0.label == parts[2] }) else {
            return "no line labelled \(parts[2])"
        }
        details[index].value = parts[3]
        try await link.ask(.setHeld(file: file.id, text: Detail.text(text, saying: details)))
        let answered = try await took(file.id, on: link)
        return "\(answered); \(try await held(of: file.id, on: link) ?? "holds no text")"
    case ("turn", 2):
        try await link.ask(.turn(file: file.id, clockwise: true))
        return try await took(file.id, on: link)
    case ("scene", 3):
        return try await scene(of: file.id, into: parts[2], on: link)
    case ("write", 3):
        let data = Data(parts[2].utf8)
        try await link.ask(.write(file: file.id, from: 0, data: data, last: true, was: file.stamp))
        return try await answer(on: link) { tell in
            switch tell {
            case .written(file.id, let stamp): "written: \(stamp.size) bytes"
            case .kept(file.id, _): "kept: the file was written by someone else"
            case .noFile(file.id, nil): "not written"
            default: nil
            }
        }
    default: break
    }
    return "not understood"
}

func cell(_ at: CellAt, of file: String, on link: Link) async throws -> String {
    try await link.ask(.cell(file: file, at: at))
    return try await answer(on: link) { tell in
        if case .cell(file, at, let text, let why) = tell {
            text.map { "typed over: \($0)" } ?? "takes no change: \(why ?? "")"
        } else {
            nil
        }
    }
}

func marks(of file: String, page: Int, on link: Link) async throws -> ([Mark], [FormField]) {
    try await link.ask(.page(file: file, page: page, width: 600))
    return try await answer(on: link) { tell in
        switch tell {
        case .marks(file, page, _, let marks, let fields): (marks, fields)
        case .noPages(file): ([], [])
        default: nil
        }
    }
}

func fields(of file: String, page: Int, on link: Link) async throws -> String {
    let fields = try await marks(of: file, page: page, on: link).1
    let said = fields.map { field in
        "\(field.field): \(field.text ?? (field.checked == true ? "on" : "off"))"
    }
    return said.isEmpty ? "no fields" : said.joined(separator: ", ")
}

func held(of file: String, on link: Link) async throws -> String? {
    try await link.ask(.held(file: file))
    return try await answer(on: link) { tell in
        if case .held(file, let text, _) = tell { .some(text) } else { nil }
    }
}
