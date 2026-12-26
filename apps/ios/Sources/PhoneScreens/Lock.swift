import LocalAuthentication
import PhoneLink
import SwiftUI

#if canImport(UIKit)
    import UIKit
#endif

/// Whether the person holding the phone has shown they are its owner since the app was last
/// put away. A paired phone is a terminal on the computer, so it asks each time it is opened.
/// Until then the app is covered. Under the cover its screens stay as they were left.
@MainActor @Observable final class Lock {
    private(set) var open = false {
        didSet { if open { cover.lift() } }
    }
    /// The computer's theme, which the cover, a window of its own, is not told by the app's views.
    var looks: Looks?
    private var asking = false
    /// Whether the computer may be reached: the owner is here, or is being asked for.
    var lets: Bool { open || asking }
    /// It asked since the app was last put away. After a no it asks when Unlock is pressed: the
    /// system's prompt makes the app inactive and active again, which is no coming back to it.
    private(set) var asked = false
    @ObservationIgnored private let cover = Cover()

    /// Covers the app before this returns: as it leaves the front the system takes a picture of it,
    /// to show among the other apps.
    func close() {
        open = false
        asked = false
        cover.lower(for: self)
    }

    /// Opens with nothing asked: there is no computer to reach yet.
    func pass() { open = true }

    /// Asks the system for the owner's face, finger or passcode. A phone with none of them set
    /// has nothing to ask with, and opens.
    func ask() async {
        guard !open, !asking else { return }
        asking = true
        asked = true
        defer { asking = false }
        cover.lower(for: self)
        #if DEBUG
            // A test has no face to show. Only a build made for testing reads this.
            if UserDefaults.standard.bool(forKey: "unlocked") {
                open = true
                return
            }
        #endif
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else {
            open = true
            return
        }
        let shown = try? await context.evaluatePolicy(
            .deviceOwnerAuthentication, localizedReason: "Unlock Northroom")
        open = shown ?? false
    }
}

/// A window over all the app's others, with what they present: a sheet, an alert, the keyboard.
@MainActor private final class Cover {
    #if canImport(UIKit)
        private var window: UIWindow?
        private var under: [UIWindow] = []

        func lower(for lock: Lock) {
            guard window == nil,
                let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first
            else { return }
            under = scene.windows
            for one in under {
                one.endEditing(true)
                one.accessibilityElementsHidden = true
            }
            let window = UIWindow(windowScene: scene)
            window.windowLevel = .alert + 1
            let shown = under.first?.rootViewController?.traitCollection.userInterfaceStyle
            window.overrideUserInterfaceStyle = shown ?? .unspecified
            window.rootViewController = UIHostingController(rootView: LockedScreen(lock: lock))
            window.isHidden = false
            window.layoutIfNeeded()
            self.window = window
        }

        func lift() {
            for one in under { one.accessibilityElementsHidden = false }
            under = []
            window?.isHidden = true
            window = nil
        }
    #else
        func lower(for lock: Lock) {}
        func lift() {}
    #endif
}

/// Shown over everything until the owner has unlocked.
struct LockedScreen: View {
    let lock: Lock
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let accent = lock.looks.flatMap { Skin(scheme == .dark ? $0.dark : $0.light).accent }
        ContentUnavailableView {
            Label("Northroom Is Locked", systemImage: "lock.fill")
        } actions: {
            Button("Unlock") { Task { await lock.ask() } }.foregroundStyle(accent ?? .accentColor)
        }
    }
}
