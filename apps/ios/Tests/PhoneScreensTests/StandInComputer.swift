import Foundation
import IrohLib
import PhoneLink

@testable import PhoneScreens

/// A computer on a real link on this Mac, with a drive of its own. As the app does, it knows what is
/// in a folder once it has listed it, and nothing after it started again, when a file has the id it
/// had unless it was written anew since: most programs save by putting a new file in its place.
actor StandInComputer {
    struct File {
        var name: String
        var folder: String?
        var text: String
        var changed = 1
        var isFolder = false
        /// What it is known by now, when not by its first id.
        var id: String?
        var isNew = false
    }

    /// The drive, by the id each file had first.
    private(set) var files: [String: File]
    /// What was asked of it, as `type file`, in order.
    private(set) var asked: [String] = []
    /// How many devices are connected.
    private(set) var linked = 0
    private var known: Set<String> = []
    private var links: [Connection] = []
    private let endpoint: Endpoint
    private let secret = Link.newSecret()
    /// Whether a device that dials is made to wait for the answer to its greeting.
    private var holds = false
    /// Whether the code of its link was used before.
    private let isSpent: Bool
    /// How the voice of the agent in its session stands; `nil` where no agent has one.
    private var voice: [String: Any]?
    /// What it says of a call it is asked for, beside its id.
    private let answersCall: [String: Any]
    /// The key it dials others with, and who it knows the person's devices to be; `nil` for one from
    /// before devices were a set.
    private let device: String?
    private(set) var devices: DeviceSet?
    private var isTakenOut = false
    /// When it says it took the phone out, where it says so.
    private var tookOutAt: UInt64?

    init(
        files: [String: File], isSpent: Bool = false, answersCall: [String: Any]? = nil, device: String? = nil,
        joined: UInt64 = 1
    ) async throws {
        self.files = files
        self.device = device
        self.isSpent = isSpent
        self.answersCall = answersCall ?? [:]
        voice = answersCall.map { _ in ["offers": true] }
        let builder = EndpointBuilder()
        builder.applyMinimal()
        try builder.secretKey(bytes: secret)
        try builder.bindAddr(addr: "127.0.0.1:0")
        builder.relayMode(mode: RelayMode.disabled())
        builder.alpns(alpns: [Data("northroom/1".utf8)])
        endpoint = try await builder.bind()
        Task { await self.accept() }
        guard let device else { return }
        let key = endpoint.id().toBytes().map { String(format: "%02x", $0) }.joined()
        let at = DeviceSet.At(key: key, direct: endpoint.boundSockets().filter { $0.hasPrefix("127.") })
        devices = DeviceSet(members: [.init(key: device, name: "Stand-in \(device.prefix(1))", joined: joined, at: at)])
    }

    /// Takes over what a device `said`, as the app does.
    private func hear(_ said: DeviceSet) {
        guard var known = devices else { return }
        var gone = said.gone ?? []
        if let left = gone.first(where: { $0.key == device }) {
            // It hears that only from one it was just paired with: it was paired since.
            known.members[0].joined = max(known.members[0].joined, left.when + 1)
            gone.removeAll { $0 == left }
        }
        known.members.removeAll { one in gone.contains { $0.key == one.key } }
        for one in said.members where !known.members.contains(where: { $0.key == one.key }) {
            if !gone.contains(where: { $0.key == one.key && $0.when >= one.joined }) { known.members.append(one) }
        }
        known.gone = gone.isEmpty ? nil : gone
        devices = known
    }

    func takeOutThePhone(at when: UInt64? = nil) {
        isTakenOut = true
        tookOutAt = when
        cut()
    }

    /// It says that the device with `key` was paired at `joined`.
    func says(_ key: String, joined: UInt64) {
        guard let at = devices?.members.firstIndex(where: { $0.key == key }) else { return }
        devices?.members[at].joined = joined
    }

    /// The link that pairs with it.
    var pairing: String {
        let key = endpoint.id().toBytes().map { String(format: "%02x", $0) }.joined()
        let at = endpoint.boundSockets().filter { $0.hasPrefix("127.") }.map { "&at=" + $0 }.joined()
        return "northroom://pair?key=\(key)&code=code&name=Stand-in" + at
    }

    func close() async { try? await endpoint.close() }

    /// Its app starts again: every link ends, and it knows of no file until it lists it.
    func startAgain() {
        known = []
        for (id, file) in files where file.isNew { files[id]?.id = "\(id)-\(file.changed)" }
        cut()
    }

    func cut() {
        for link in links { try? link.close(errorCode: 0, reason: Data()) }
        links = []
    }

    func hold(_ holds: Bool) { self.holds = holds }

    /// An agent writes the file `id`.
    func write(_ text: String, to id: String) {
        files[id]?.text = text
        files[id]?.changed += 1
        files[id]?.isNew = true
    }

    func text(of id: String) -> String? { files[id]?.text }

    func forgetAsked() { asked = [] }

    private func accept() async {
        while let incoming = await endpoint.acceptNext() {
            guard let connection = try? await incoming.accept().connect() else { continue }
            links.append(connection)
            Task { await self.serve(connection) }
        }
    }

    private func serve(_ connection: Connection) async {
        guard let stream = try? await connection.acceptBi() else { return }
        let (send, receive) = (stream.send(), stream.recv())
        linked += 1
        defer { linked -= 1 }
        while let header = try? await receive.readExact(size: 4),
            let bytes = try? await receive.readExact(size: header.reduce(UInt32(0)) { $0 << 8 | UInt32($1) }),
            let ask = try? JSONSerialization.jsonObject(with: bytes) as? [String: Any]
        {
            while holds { try? await Task.sleep(for: .milliseconds(20)) }
            for tell in answers(to: ask) {
                guard let bytes = try? JSONSerialization.data(withJSONObject: tell) else { continue }
                var length = UInt32(bytes.count).bigEndian
                try? await send.writeAll(buf: Data(bytes: &length, count: 4) + bytes)
            }
        }
    }

    /// What it draws for every flowchart.
    static let sketches = Sketches(
        light: Sketch(svg: "<svg/>", width: 80, height: 120), dark: Sketch(svg: "<svg/>", width: 80, height: 120))

    private var history: [String: Any] {
        [
            "type": "history", "session": "s1", "conversation": "c1", "from": 0, "total": 0,
            "parts": [Any](), "voice": voice ?? [:],
        ]
    }

    private func answers(to ask: [String: Any]) -> [[String: Any]] {
        let type = ask["type"] as? String ?? ""
        let id = ask["file"] as? String ?? ask["folder"] as? String ?? ask["text"] as? String ?? ""
        asked.append(id.isEmpty ? type : "\(type) \(id)")
        let first = files.first { ($0.value.id ?? $0.key) == id }?.key ?? id
        let file = known.contains(id) ? files[first] : nil
        switch type {
        case _ where isTakenOut:
            let refused: [String: Any] = ["type": "refused", "why": "taken-out"]
            return [tookOutAt.map { refused.merging(["when": $0]) { $1 } } ?? refused]
        case "set":
            guard let bytes = try? JSONSerialization.data(withJSONObject: ask),
                let said = try? JSONDecoder().decode(DeviceSet.self, from: bytes)
            else { return [] }
            hear(said)
            guard let devices, let known = try? JSONEncoder().encode(devices),
                let tell = try? JSONSerialization.jsonObject(with: known) as? [String: Any]
            else { return [] }
            return [tell.merging(["type": "set"]) { $1 }]
        case "pair" where isSpent: return [["type": "refused", "why": "wrong-code"]]
        case "pair", "hello":
            let shell = ["id": "s1", "name": "zsh", "folder": "Work", "doing": "", "agent": "", "activity": "idle"]
            let agent = shell.merging(["bridge": "c1", "agent": "codex"]) { $1 }
            let can = ["write", "change", "diagrams"] + (voice == nil ? [] : ["history", "hear", "call"]) + (device == nil ? [] : ["set"])
            return [
                ["type": "welcome", "host": "Stand-in", "can": can],
                ["type": "sessions", "sessions": [voice == nil ? shell : agent]],
            ].dropLast(type == "pair" ? 1 : 0)
        case "hear" where ask["session"] != nil: return [history]
        case "call":
            let token = ask["token"] ?? ""
            voice?["call"] = answersCall.merging(["id": token]) { $1 }
            return [["type": "receipt", "token": token, "ok": true], history]
        case "resolve":
            return [["type": "receipt", "token": ask["token"] ?? "", "ok": true, "value": ask["path"] ?? ""]]
        case "list":
            guard id.isEmpty || file != nil else { return [["type": "no-folder", "folder": id]] }
            let within = files.filter { ($0.value.folder ?? "") == id }
            known.formUnion(within.map { $0.value.id ?? $0.key })
            let items = within.sorted { $0.key < $1.key }.map { id, file -> [String: Any] in
                let id = file.id ?? id
                if file.isFolder { return ["id": id, "name": file.name, "kind": "folder"] }
                return [
                    "id": id, "name": file.name, "kind": "file", "size": file.text.utf8.count,
                    "extension": (file.name as NSString).pathExtension, "changed": file.changed,
                ]
            }
            var tell: [String: Any] = ["type": "folder", "name": files[id]?.name ?? "Drive", "items": items]
            if !id.isEmpty { tell["folder"] = id }
            return [tell]
        case "read":
            guard let file else { return [["type": "no-file", "file": id]] }
            let from = ask["from"] as? Int ?? 0, bytes = Data(file.text.utf8)
            let piece = bytes.dropFirst(from).prefix(ask["length"] as? Int ?? 0)
            return [
                [
                    "type": "bytes", "file": id, "from": from, "size": bytes.count,
                    "data": Data(piece).base64EncodedString(),
                ]
            ]
        case "write":
            guard let file, let bytes = Data(base64Encoded: ask["data"] as? String ?? "") else {
                return [["type": "no-file", "file": id]]
            }
            if let was = ask["was"] as? [String: Int],
                was != ["size": file.text.utf8.count, "changed": file.changed]
            {
                return [["type": "kept", "file": id, "size": file.text.utf8.count, "changed": file.changed]]
            }
            files[first]?.text = String(decoding: bytes, as: UTF8.self)
            files[first]?.changed += 1
            return [["type": "written", "file": id, "size": bytes.count, "changed": file.changed + 1]]
        case "pages":
            guard file?.name.hasSuffix(".pdf") == true else { return [["type": "no-pages", "file": id]] }
            return [["type": "pages", "file": id, "width": 600, "height": 800, "count": 1]]
        case "table": return [["type": "no-table", "file": id]]
        case "diagram":
            let token = ask["token"] ?? ""
            guard (ask["source"] as? String)?.hasPrefix("flowchart") == true else {
                return [["type": "no-diagram", "token": token, "why": "Not a diagram"]]
            }
            let sketch: [String: Any] = ["svg": "<svg/>", "width": 80, "height": 120]
            return [["type": "diagram", "token": token, "light": sketch, "dark": sketch]]
        default: return []
        }
    }
}
