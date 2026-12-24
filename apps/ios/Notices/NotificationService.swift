import PhoneNotice
import UserNotifications

/// Runs when a notice arrives, before it is shown: opens what was sealed and puts it into
/// words, and rings for one that is an alarm. A notice that can't be opened is shown as Apple
/// was given it, which says only that something waits.
final class NotificationService: UNNotificationServiceExtension {
    /// The notice whose alarm is being set, to be shown with its own sound if that takes longer
    /// than the system gives.
    private var waiting: (() -> Void)?

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler deliver: @escaping (UNNotificationContent) -> Void
    ) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent,
            let sealed = content.userInfo["sealed"] as? String,
            let key = NoticeKey.load()
        else { return deliver(request.content) }
        if let notice = Notice(sealed: sealed, key: key) {
            notice.write(to: content)
            return deliver(content)
        }
        guard let notice = ProgramNotice(sealed: sealed, key: key) else {
            return deliver(request.content)
        }
        notice.write(to: content)
        guard notice.level == .alarm else { return deliver(content) }
        waiting = { deliver(content) }
        // The system may be asking the person whether alarms may ring: the words don't wait.
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) { self.show() }
        Task { @MainActor in
            // One sent twice is shown under one name, and has rung.
            let shown = await UNUserNotificationCenter.current().deliveredNotifications()
            let rung = shown.contains { $0.request.identifier == request.identifier }
            var rings = false
            if !rung { rings = await notice.ring() }
            if rung || rings { content.sound = nil }
            self.show()
        }
    }

    override func serviceExtensionTimeWillExpire() {
        DispatchQueue.main.async { self.show() }
    }

    /// Shows the waiting notice, once.
    private func show() {
        waiting?()
        waiting = nil
    }
}
