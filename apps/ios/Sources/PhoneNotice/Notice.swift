import CryptoKit
import Foundation
import UserNotifications

/// A notice from the computer while the app is not running: a session has come to need the
/// person, or has finished (docs/phone-link.md, Notices). It comes through Apple sealed with a
/// key only this phone and the computer have, so this is the first place it can be read.
public struct Notice: Decodable, Equatable, Sendable {
    public var session: String
    public var name: String
    public var doing: String
    public var question: String
    /// `needs-you` or `finished`.
    public var activity: String

    /// The category of a notice that can be answered Yes or No where it is shown.
    public static let answerable = "needs-you"
    public static let yes = "yes"
    public static let no = "no"
    /// Where a shown notice keeps its session's id.
    public static let sessionKey = "session"
    /// Where it keeps what the session asked, so an answer goes to that question only.
    public static let questionKey = "question"

    public var needsYou: Bool { activity == "needs-you" }

    /// Opens what the computer sealed: base64 of twelve bytes, what they seal and its tag
    /// (ChaCha20-Poly1305). `nil` when it is not this key's or was changed.
    public init?(sealed: String, key: Data) {
        guard let combined = Data(base64Encoded: sealed),
            let box = try? ChaChaPoly.SealedBox(combined: combined),
            let plain = try? ChaChaPoly.open(box, using: SymmetricKey(data: key)),
            let notice = try? JSONDecoder().decode(Notice.self, from: plain)
        else { return nil }
        self = notice
    }

    /// Puts the notice into words on `content`, in place of the line Apple was given.
    public func write(to content: UNMutableNotificationContent) {
        content.title = name
        content.subtitle = needsYou ? "Needs you" : "Finished"
        content.body = question.isEmpty ? doing : question
        content.threadIdentifier = session
        content.userInfo = [Notice.sessionKey: session, Notice.questionKey: question]
        if needsYou { content.categoryIdentifier = Notice.answerable }
    }
}

/// The key notices are sealed with: made on this phone, told to the computer over the link, and
/// kept in the keychain where the app and its notification extension both read it.
public enum NoticeKey {
    private static var query: [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "northroom-phone-notices",
            kSecAttrAccount as String: "key",
        ]
        // The group the app and the extension share, named in each one's Info.plist.
        if let group = Bundle.main.object(forInfoDictionaryKey: "NoticeKeychainGroup") as? String {
            query[kSecAttrAccessGroup as String] = group
        }
        return query
    }

    public static func load() -> Data? {
        var asked = query
        asked[kSecReturnData as String] = true
        var found: CFTypeRef?
        guard SecItemCopyMatching(asked as CFDictionary, &found) == errSecSuccess else { return nil }
        return found as? Data
    }

    /// The key, made now if there is none.
    public static func made() -> Data? {
        if let key = load() { return key }
        let key = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
        var kept = query
        kept[kSecValueData as String] = key
        // A notice comes while the phone is locked, so the key is read then too.
        kept[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(kept as CFDictionary, nil) == errSecSuccess ? key : nil
    }

    public static func forget() {
        SecItemDelete(query as CFDictionary)
    }
}
