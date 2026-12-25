import CryptoKit
import Foundation
import UserNotifications

/// A notice a program of the person's sent, rather than a session: a trade that filled, a server
/// that went quiet (docs/phone-link.md, Notices from programs). It says how loud it is to be.
///
/// It is sealed with a key made from this phone's own (`key(from:)`), so a program that runs
/// away from the computer can send without being able to read what sessions say.
public struct ProgramNotice: Decodable, Equatable, Sendable {
    public enum Level: String, Decodable, Sendable {
        /// Rings like the Clock's alarm, through silent mode and Focus, until it is stopped.
        case alarm
        /// Shown at once with a sound, through Focus.
        case important
        /// Put in the list of notices, with no sound and the screen left dark.
        case quiet
    }

    /// The same for the same event, however often it is sent.
    public var id: String
    public var level: Level
    public var title: String
    public var body: String
    /// A web page a tap opens.
    public var link: String?

    /// Where a shown notice keeps that a program sent it, and what a tap on it opens.
    public static let levelKey = "level"
    public static let linkKey = "link"
    /// Where a shown alarm keeps that it rang.
    private static let rangKey = "rang"

    /// The key programs seal with, made from the phone's notice key. It can't be turned back
    /// into that one.
    static func key(from key: Data) -> SymmetricKey {
        HKDF<SHA256>.deriveKey(
            inputKeyMaterial: SymmetricKey(data: key), info: Data("northroom program notice".utf8),
            outputByteCount: 32)
    }

    /// Opens what a program sealed: base64 of twelve bytes, what they seal and its tag
    /// (AES-256-GCM, which every platform's own library has). `nil` when it is not this phone's
    /// or was changed.
    public init?(sealed: String, key: Data) {
        guard let combined = Data(base64Encoded: sealed),
            let box = try? AES.GCM.SealedBox(combined: combined),
            let plain = try? AES.GCM.open(box, using: ProgramNotice.key(from: key)),
            let notice = try? JSONDecoder().decode(ProgramNotice.self, from: plain)
        else { return nil }
        self = notice
    }

    /// The page a tap opens, when it is one on the web: a notice must not start another app.
    public static func page(_ link: String?) -> URL? {
        guard let link, let url = URL(string: link), url.scheme?.lowercased() == "https" else {
            return nil
        }
        return url
    }

    /// Puts the notice into words on `content`, in place of the line Apple was given.
    public func write(to content: UNMutableNotificationContent) {
        content.title = title
        content.subtitle = ""
        content.body = body
        content.threadIdentifier = "programs"
        content.userInfo = [ProgramNotice.levelKey: level.rawValue]
        if let link { content.userInfo[ProgramNotice.linkKey] = link }
        content.interruptionLevel = level == .quiet ? .passive : .timeSensitive
        content.sound = level == .quiet ? nil : .default
    }

    /// The alarm that `content` shows rang, so it makes no sound of its own.
    public static func markRung(_ content: UNMutableNotificationContent) {
        content.userInfo[rangKey] = true
        content.sound = nil
    }

    /// Whether the alarm shown under the name `identifier` rang already. That a notice of the name
    /// is among the `shown` does not say so: it may have been less loud, or come before it could
    /// be opened or alarms were allowed.
    public static func hasRung(_ identifier: String, among shown: [UNNotificationRequest]) -> Bool {
        shown.contains { $0.identifier == identifier && $0.content.userInfo[rangKey] as? Bool == true }
    }
}
