import PhoneScreens
import SwiftUI

@main
struct NorthroomApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        WindowGroup { Root() }
    }
}

/// The two things only the app's delegate is told: that the app started, which is when taps on
/// notices must have somewhere to go, and the address Apple gives this phone for notices.
final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        Notices.shared.begin()
        return true
    }

    func application(
        _ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data
    ) {
        Notices.shared.registered(token: token)
    }
}
