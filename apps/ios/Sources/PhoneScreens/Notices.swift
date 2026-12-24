import Foundation
import PhoneLink
import PhoneNotice
import UserNotifications

#if canImport(UIKit)
    import UIKit
#endif

/// The phone's side of notices: asking the person whether it may show them, getting this
/// phone's address from Apple for the computer to send to, and what a tap on one does. A
/// notice is shown by the system while the app is not on screen; on screen, the inbox already
/// shows what waits.
@MainActor
@Observable
public final class Notices: NSObject, UNUserNotificationCenterDelegate {
    public static let shared = Notices()

    /// This phone's address at Apple, as hex, once Apple gave one.
    public private(set) var token: String?
    /// The session whose notice the person tapped, until the inbox has opened it.
    public var tapped: String?
    /// The app's connection, when its screens are up.
    weak var phone: Phone?

    /// Whether Apple's test service gave the address, as it does for an app run from Xcode.
    /// Read from how the app was signed, not how it was built: a release build put on a phone
    /// from Xcode still gets a test address.
    static let sandbox: Bool = {
        #if targetEnvironment(simulator)
            return true
        #else
            guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
                let profile = try? String(contentsOf: url, encoding: .isoLatin1),
                let named = profile.range(of: "<key>aps-environment</key>")
            else { return false }
            return profile[named.upperBound...].prefix(60).contains("development")
        #endif
    }()

    /// A check drives the app with nobody to answer the system's question, unless it is a
    /// check of notices, which answers it.
    private var checked: Bool {
        #if DEBUG
            let given = UserDefaults.standard
            return given.bool(forKey: "unlocked") && !given.bool(forKey: "notices")
        #else
            return false
        #endif
    }

    /// Registers for taps and clears legacy actions. Called
    /// as the app starts, before a tap that started it is handed over.
    public func begin() {
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        // A notice has no live request identity. Review on the unlocked
        // phone after refreshing the conversation, never by a blind key.
        center.setNotificationCategories([])
    }

    /// Asks the person, the first time, whether notices may be shown, and Apple for this
    /// phone's address. Called once a computer is paired, when the question makes sense.
    func ask() async {
        guard !checked else { return }
        let center = UNUserNotificationCenter.current()
        guard (try? await center.requestAuthorization(options: [.alert, .sound])) == true else {
            return
        }
        #if canImport(UIKit)
            UIApplication.shared.registerForRemoteNotifications()
        #endif
    }

    /// Apple gave this phone's address.
    public func registered(token: Data) {
        self.token = token.map { String(format: "%02x", $0) }.joined()
        Task { await phone?.tellNotices() }
    }

    // Both of the system's calls below are answered on the main thread, as it requires of
    // whoever tells it they are done.

    /// The app is on screen: the inbox shows what a session waits with, so that is not shown
    /// over it. What a program sent is nowhere else, so it is shown as it is anywhere.
    public func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        switch Notices.program(of: notification.request.content.userInfo)?.level {
        case .alarm, .important: [.banner, .list, .sound]
        case .quiet: .list
        case nil: []
        }
    }

    public func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        if let program = Notices.program(of: info) {
            await ProgramNotice.askToRing()
            #if canImport(UIKit)
                if let page = ProgramNotice.page(program.link) {
                    await UIApplication.shared.open(page)
                }
            #endif
            return
        }
        guard let session = Notices.session(of: info) else { return }
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier { tapped = session }
    }

    /// The app came on screen: the inbox shows what waits, and a session's notice left behind
    /// could be answered later as if it were a newer question. A program's stays until the
    /// person clears it. One being there means a program sends to this phone, which is when the
    /// question of letting notices ring makes sense; the system asks it once.
    public func seen() async {
        let center = UNUserNotificationCenter.current()
        let shown = await center.deliveredNotifications().map(\.request)
        let programs = shown.filter { Notices.program(of: $0.content.userInfo) != nil }
        let kept = Set(programs.map(\.identifier))
        center.removeDeliveredNotifications(
            withIdentifiers: shown.map(\.identifier).filter { !kept.contains($0) })
        if !programs.isEmpty { await ProgramNotice.askToRing() }
    }

    /// How loud a notice a program sent is, and what a tap on it opens; `nil` for a session's.
    /// One the extension could not open in time is opened here.
    private static func program(
        of info: [AnyHashable: Any]
    ) -> (level: ProgramNotice.Level, link: String?)? {
        if let level = (info[ProgramNotice.levelKey] as? String).flatMap(ProgramNotice.Level.init) {
            return (level, info[ProgramNotice.linkKey] as? String)
        }
        guard let sealed = info["sealed"] as? String, let key = NoticeKey.load(),
            let notice = ProgramNotice(sealed: sealed, key: key)
        else { return nil }
        return (notice.level, notice.link)
    }

    /// The session a shown notice is about. One the extension could not open in time is shown
    /// still sealed, and is opened here so a tap on it leads to its session all the same.
    private static func session(of info: [AnyHashable: Any]) -> String? {
        if let session = info[Notice.sessionKey] as? String { return session }
        guard let sealed = info["sealed"] as? String, let key = NoticeKey.load() else { return nil }
        return Notice(sealed: sealed, key: key)?.session
    }
}
