import Foundation
import PhoneLink
import Security

/// A folder of the computer's drive whose new files the inbox tells of, by the names that lead
/// to it from the top: the computer's ids last only while its Northroom runs.
public struct Followed: Codable, Hashable, Identifiable, Sendable {
    public var path: [String]
    public var id: String { path.joined(separator: "/") }
    public var name: String { path.last ?? "" }
}

/// One row of the inbox.
public struct Note: Codable, Hashable, Identifiable, Sendable {
    public enum What: Codable, Hashable, Sendable {
        /// A session started for an ask, came to need the person, or finished. `doing` is what
        /// it said it was doing, or what was asked of it.
        case session(id: String, name: String, activity: Activity, doing: String)
        /// A file that is new in a followed folder.
        case file(name: String, kind: String, folder: [String])
    }

    public var id = UUID()
    public var at = Date()
    /// The person has opened it.
    public var read = false
    /// The first words of a file, when they could be read.
    public var preview = ""
    public var what: What

    /// The session the row is for, when it is for one.
    public var session: String? {
        if case .session(let id, _, _, _) = what { id } else { nil }
    }
}

/// A chat with the person's agent: what was asked and what it answered, a turn at a time. The
/// computer keeps it too, as a page in its Chats folder.
public struct Chat: Codable, Hashable, Identifiable, Sendable {
    public struct Turn: Codable, Hashable, Sendable {
        public var asked: String
        /// Only the name of a supported program, never custom arguments.
        var agent: String?
        /// A local error is never part of the history sent on the next turn.
        var failed: Bool?
        /// What the agent answered, once it has.
        public var answer: String?
        public var at = Date()
    }

    public var id = UUID()
    /// The page's name in the computer's Chats folder, once the first turn is asked.
    public var name = ""
    /// The file the chat is about, as its path from the top of the drive, when it is about one.
    public var about: String?
    public var turns: [Turn] = []
    /// The person has seen its last answer.
    public var read = true

    /// When it was last written to.
    public var at: Date { turns.last?.at ?? .distantPast }
    /// Whether the agent has yet to answer.
    public var waiting: Bool { turns.last.map { $0.answer == nil } ?? false }
}

/// What this device keeps between runs: its private key, in the keychain, and the computer it
/// paired with.
struct Keep {
    private static let computerName = "computer"
    private static let secretQuery: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "northroom-phone-link",
        kSecAttrAccount as String: "device-key",
    ]

    var computer: Computer? {
        get {
            UserDefaults.standard.data(forKey: Keep.computerName).flatMap {
                try? JSONDecoder().decode(Computer.self, from: $0)
            }
        }
        nonmutating set {
            let data = newValue.flatMap { try? JSONEncoder().encode($0) }
            UserDefaults.standard.set(data, forKey: Keep.computerName)
        }
    }

    /// The folders whose new files the inbox tells of.
    var followed: [Followed] {
        get { kept("followed") ?? [] }
        nonmutating set { keep(newValue, as: "followed") }
    }

    /// The tabs of the bar.
    var bar: Bar {
        get { kept("bar") ?? Bar() }
        nonmutating set { keep(newValue, as: "bar") }
    }

    /// The inbox, in the order its rows came.
    var notes: [Note] {
        get { kept("notes") ?? [] }
        nonmutating set { keep(newValue, as: "notes") }
    }

    /// The chats that have a turn, in the order they were started.
    var chats: [Chat] {
        get { kept("chats") ?? [] }
        nonmutating set { keep(newValue, as: "chats") }
    }

    /// The names of the files already told of, by followed folder.
    var told: [String: [String]] {
        get { kept("told") ?? [:] }
        nonmutating set { keep(newValue, as: "told") }
    }

    private func kept<T: Decodable>(_ key: String) -> T? {
        UserDefaults.standard.data(forKey: key).flatMap { try? JSONDecoder().decode(T.self, from: $0) }
    }

    private func keep<T: Encodable>(_ value: T, as key: String) {
        UserDefaults.standard.set(try? JSONEncoder().encode(value), forKey: key)
    }

    /// The command that starts the person's agent in a terminal.
    var agent: String {
        get { UserDefaults.standard.string(forKey: "agent") ?? "claude" }
        nonmutating set { UserDefaults.standard.set(newValue, forKey: "agent") }
    }

    /// This device's private key: the one kept, or a new one, kept for next time.
    func secret() -> Data {
        var query = Keep.secretQuery
        query[kSecReturnData as String] = true
        var found: CFTypeRef?
        if SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess,
            let kept = found as? Data, kept.count == 32
        {
            return kept
        }
        let fresh = Link.newSecret()
        var item = Keep.secretQuery
        item[kSecValueData as String] = fresh
        // Never leaves this device, and is there for a reconnect before the first unlock.
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemDelete(Keep.secretQuery as CFDictionary)
        SecItemAdd(item as CFDictionary, nil)
        return fresh
    }

    /// Forgets the computer and this device's key, so a later pairing is as a new device.
    func forget() {
        computer = nil
        followed = []
        bar = Bar()
        notes = []
        chats = []
        told = [:]
        SecItemDelete(Keep.secretQuery as CFDictionary)
    }
}
