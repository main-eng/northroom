import Foundation
import UserNotifications

/// How loud a session's notice is on this phone, which the person chooses in Settings. A
/// program's notice says for itself (`ProgramNotice.Level`).
public enum SessionAlert: String, Sendable {
    /// Shown, with no sound and no vibration: what a phone does until the person chooses.
    case silent
    case vibrate
    case sound

    /// A second of silence in the app's bundle. A phone vibrates only for a notice that has a
    /// sound, and Apple gives no other way to ask for it, so this is the sound of one that is
    /// only to be felt. A name the system can't find plays its own sound instead.
    static let silence = "Silence.caf"

    private static let name = "session-alert"

    /// What the person chose.
    public static var chosen: SessionAlert {
        get {
            let kept = Shared.load(name).map { String(decoding: $0, as: UTF8.self) }
            return kept.flatMap(SessionAlert.init) ?? .silent
        }
        set {
            Shared.forget(name)
            Shared.add(Data(newValue.rawValue.utf8), as: name)
        }
    }

    var notificationSound: UNNotificationSound? {
        switch self {
        case .silent: nil
        case .vibrate: UNNotificationSound(named: UNNotificationSoundName(SessionAlert.silence))
        case .sound: .default
        }
    }
}
