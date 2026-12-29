import Foundation
import PhoneLink
import Security

/// One row of the inbox: a session that was started for an ask, came to need the person, or
/// finished.
public struct Note: Codable, Hashable, Identifiable, Sendable {
    public var id = UUID()
    public var at = Date()
    /// The person has opened it.
    public var read = false
    /// The first words of what its agent last said.
    public var preview = ""
    public var session: String
    public var name: String
    public var activity: Activity
    /// What it said it was doing, or what was asked of it.
    public var doing: String
}

/// What this device keeps between runs: its private key, in the keychain, the computer it shows and
/// the person's others, and what it last showed of each.
struct Keep {
    /// Where all but the key is kept. A test has a place of its own, and a key, so it touches nothing
    /// the app keeps.
    var store = UserDefaults.standard
    var key: Data?

    private static let computerName = "computer"
    /// What is kept of the computer that is shown, and aside by its key while another is (`turn`).
    private static let ofOne = ["bar", "looks", "home", "holds", "can", "notes"]
    private static let secretQuery: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "northroom-phone-link",
        kSecAttrAccount as String: "device-key",
    ]

    var computer: Computer? {
        get {
            store.data(forKey: Keep.computerName).flatMap {
                try? JSONDecoder().decode(Computer.self, from: $0)
            }
        }
        nonmutating set {
            let data = newValue.flatMap { try? JSONEncoder().encode($0) }
            store.set(data, forKey: Keep.computerName)
        }
    }

    /// The person's other computers.
    var others: [Computer] {
        get { kept("others") ?? [] }
        nonmutating set { keep(newValue, as: "others") }
    }

    /// The devices the person took out.
    var gone: [DeviceSet.Gone] {
        get { kept("gone") ?? [] }
        nonmutating set { keep(newValue, as: "gone") }
    }

    /// When this phone was paired last.
    var joined: UInt64 {
        get { kept("joined") ?? 0 }
        nonmutating set { keep(newValue, as: "joined") }
    }

    /// The set each other computer was last told, by its key.
    var setsTold: [String: DeviceSet] {
        get { kept("setsTold") ?? [:] }
        nonmutating set { keep(newValue, as: "setsTold") }
    }

    /// Turns from the computer with the key `old` to the one with `new`: what is kept of the first is
    /// put aside, and what was of the second is there again.
    func turn(from old: String, to new: String) {
        guard old != new else { return }
        for name in Keep.ofOne {
            store.set(store.data(forKey: name), forKey: "\(name)@\(old)")
            store.set(store.data(forKey: "\(name)@\(new)"), forKey: name)
            store.removeObject(forKey: "\(name)@\(new)")
        }
    }

    /// Lets go of what was put aside of the computer with `key`.
    func forget(aside key: String) {
        for name in Keep.ofOne { store.removeObject(forKey: "\(name)@\(key)") }
        setsTold[key] = nil
    }

    /// The tabs of the bar.
    var bar: Bar {
        get { kept("bar") ?? Bar() }
        nonmutating set { keep(newValue, as: "bar") }
    }

    /// The computer's theme, so the app opens in it.
    var looks: Looks? {
        get { kept("looks") }
        nonmutating set { keep(newValue, as: "looks") }
    }

    /// The pages of the computer's Home and how tall what each holds is, so the app opens on them
    /// where they stand and asks for them at once.
    var home: [PinnedPage]? {
        get { kept("home") }
        nonmutating set { keep(newValue, as: "home") }
    }
    var holds: [String: CGFloat] {
        get { kept("holds") ?? [:] }
        nonmutating set { keep(newValue, as: "holds") }
    }

    /// The messages the computer took when it was last reached.
    var can: Set<String> {
        get { kept("can") ?? [] }
        nonmutating set { keep(newValue, as: "can") }
    }

    /// The inbox, in the order its rows came.
    var notes: [Note] {
        get { kept("notes") ?? [] }
        nonmutating set { keep(newValue, as: "notes") }
    }

    private func kept<T: Decodable>(_ key: String) -> T? {
        store.data(forKey: key).flatMap { try? JSONDecoder().decode(T.self, from: $0) }
    }

    private func keep<T: Encodable>(_ value: T, as key: String) {
        store.set(try? JSONEncoder().encode(value), forKey: key)
    }

    /// The command that starts the person's agent in a terminal.
    var agent: String {
        get { store.string(forKey: "agent") ?? "claude" }
        nonmutating set { store.set(newValue, forKey: "agent") }
    }

    /// This device's private key: the one kept, or a new one, kept for next time.
    func secret() -> Data {
        if let key { return key }
        var query = Keep.secretQuery
        query[kSecReturnData as String] = true
        var found: CFTypeRef?
        if SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess,
            let kept = found as? Data, kept.count == 32
        {
            return kept
        }
        let fresh = Link.newSecret()
        Keep.put(secret: fresh)
        return fresh
    }

    private static func put(secret: Data) {
        var item = Keep.secretQuery
        item[kSecValueData as String] = secret
        // Never leaves this device, and is there for a reconnect before the first unlock.
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemDelete(Keep.secretQuery as CFDictionary)
        SecItemAdd(item as CFDictionary, nil)
    }

    /// Forgets every computer and this device's key, so a later pairing is as a new device.
    func forget() {
        for other in others { forget(aside: other.key) }
        others = []
        gone = []
        setsTold = [:]
        joined = 0
        computer = nil
        bar = Bar()
        notes = []
        looks = nil
        home = nil
        holds = [:]
        can = []
        // What earlier versions kept: quick chats, and folders followed for their new files.
        for old in ["chats", "followed", "told"] { store.removeObject(forKey: old) }
        if key == nil { SecItemDelete(Keep.secretQuery as CFDictionary) }
    }
}
