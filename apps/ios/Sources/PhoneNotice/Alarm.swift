import CryptoKit
import Foundation

#if os(iOS)
    import AlarmKit
    import OSLog
    import SwiftUI

    /// What an alarm carries beside its title: nothing. AlarmKit asks for a type.
    @available(iOS 26.0, *)
    struct NoticeAlarm: AlarmMetadata {}
#endif

extension ProgramNotice {
    /// The alarm's name on this phone: one for each notice, so the same one never rings twice
    /// at once.
    var alarmID: UUID {
        let hash = Array(SHA256.hash(data: Data(id.utf8)))
        return hash.withUnsafeBytes { UUID(uuid: $0.loadUnaligned(as: uuid_t.self)) }
    }

    /// Whether the person was asked, now or before, and lets notices ring as alarms. Asked in
    /// the app: the system shows no question for its extension.
    @discardableResult
    public static func askToRing() async -> Bool {
        #if os(iOS)
            if #available(iOS 26.0, *) {
                return (try? await AlarmManager.shared.requestAuthorization()) == .authorized
            }
        #endif
        return false
    }

    /// Rings now, as the Clock's alarms do: through silent mode and Focus, until it is stopped.
    /// `false` when this phone can't or may not, so the notice has to make its own sound.
    public func ring() async -> Bool {
        #if os(iOS)
            if #available(iOS 26.0, *) {
                let attributes = AlarmAttributes<NoticeAlarm>(
                    presentation: AlarmPresentation(alert: alert), tintColor: .red)
                // A moment ahead: a time that has passed when it is read is refused.
                let soon = Alarm.Schedule.fixed(Date(timeIntervalSinceNow: 2))
                do {
                    _ = try await AlarmManager.shared.schedule(
                        id: alarmID, configuration: .alarm(schedule: soon, attributes: attributes))
                    return true
                } catch {
                    let log = Logger(subsystem: "com.northroom.phone", category: "notices")
                    log.error("An alarm was not set: \(error, privacy: .public)")
                    return false
                }
            }
        #endif
        return false
    }

    #if os(iOS)
        @available(iOS 26.0, *)
        private var alert: AlarmPresentation.Alert {
            let title = LocalizedStringResource(stringLiteral: title)
            if #available(iOS 26.1, *) { return AlarmPresentation.Alert(title: title) }
            let stop = AlarmButton(text: "Stop", textColor: .white, systemImageName: "stop.fill")
            return AlarmPresentation.Alert(title: title, stopButton: stop)
        }
    #endif
}
