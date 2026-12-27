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

    /// Where a shown notice keeps its session's id.
    public static let sessionKey = "session"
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

    /// Puts the notice into words on `content`, in place of the line Apple was given, as loud as
    /// `alert` says.
    public func write(to content: UNMutableNotificationContent, alert: SessionAlert) {
        content.title = name
        content.subtitle = needsYou ? "Needs you" : "Finished"
        content.body = question.isEmpty ? doing : question
        content.threadIdentifier = session
        content.userInfo = [Notice.sessionKey: session]
        content.categoryIdentifier = ""
        content.sound = alert.notificationSound
    }
}

/// The key notices are sealed with: made on this phone, told to the computer over the link, and
/// kept where the app and its notification extension both read it (`Shared`).
public enum NoticeKey {
    public static func load() -> Data? { Shared.load("key") }

    /// The key, made now if there is none.
    public static func made() -> Data? {
        if let key = load() { return key }
        let key = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
        return Shared.add(key, as: "key") ? key : nil
    }

    public static func forget() { Shared.forget("key") }
}
