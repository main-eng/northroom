import PhoneNotice
import UserNotifications

/// Runs when a notice arrives, before it is shown: opens what the computer sealed and puts it
/// into words. A notice that can't be opened is shown as Apple was given it, which says only
/// that something waits.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler deliver: @escaping (UNNotificationContent) -> Void
    ) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent,
            let sealed = content.userInfo["sealed"] as? String,
            let key = NoticeKey.load(),
            let notice = Notice(sealed: sealed, key: key)
        else { return deliver(request.content) }
        notice.write(to: content)
        deliver(content)
    }
}
