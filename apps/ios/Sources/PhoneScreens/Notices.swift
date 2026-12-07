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

    /// Takes the taps on notices and says which can be answered where they are shown. Called
    /// as the app starts, before a tap that started it is handed over.
    public func begin() {
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        // Answering types into the person's computer, so the phone must be unlocked for it.
        let yes = UNNotificationAction(
            identifier: Notice.yes, title: "Yes", options: [.authenticationRequired])
        let no = UNNotificationAction(
            identifier: Notice.no, title: "No", options: [.authenticationRequired, .destructive])
        center.setNotificationCategories([
            UNNotificationCategory(
                identifier: Notice.answerable, actions: [yes, no], intentIdentifiers: [])
        ])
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

    /// The app is on screen: the inbox shows what waits, so nothing is shown over it.
    public func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        []
    }

    public func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        guard let session = Notices.session(of: info) else { return }
        let asked = info[Notice.questionKey] as? String
        await took(response.actionIdentifier, for: session, asked: asked)
    }

    /// The app came on screen: the inbox shows what waits, and a notice left behind could be
    /// answered later as if it were a newer question.
    public func seen() {
        UNUserNotificationCenter.current().removeAllDeliveredNotifications()
    }

    /// The session a shown notice is about. One the extension could not open in time is shown
    /// still sealed, and is opened here so a tap on it leads to its session all the same.
    private static func session(of info: [AnyHashable: Any]) -> String? {
        if let session = info[Notice.sessionKey] as? String { return session }
        guard let sealed = info["sealed"] as? String, let key = NoticeKey.load() else { return nil }
        return Notice(sealed: sealed, key: key)?.session
    }

    private func took(_ action: String, for session: String, asked: String?) async {
        switch action {
        case Notice.yes: await answer(session, asked: asked, yes: true)
        case Notice.no: await answer(session, asked: asked, yes: false)
        case UNNotificationDefaultActionIdentifier: tapped = session
        default: break
        }
    }

    /// Answers `session` from its notice, with the app not on screen: connects, answers only
    /// if the session still asks what the notice showed, and lets the link go again. A notice
    /// shown without its words can't be answered: nobody read the question.
    private func answer(_ session: String, asked: String?, yes: Bool) async {
        guard let asked else { return }
        let phone = self.phone ?? Phone()
        let wasResting = !phone.linked
        await phone.wake()
        if await phone.stillAsks(session, asked) {
            await phone.answer(session, yes: yes)
            // Time for the key to leave before the link closes.
            try? await Task.sleep(for: .milliseconds(300))
        }
        // The person may have opened the app meanwhile, and it needs its link.
        if wasResting, !onScreen { await phone.rest() }
    }

    private var onScreen: Bool {
        #if canImport(UIKit)
            UIApplication.shared.applicationState == .active
        #else
            false
        #endif
    }
}
