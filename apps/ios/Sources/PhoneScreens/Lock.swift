import LocalAuthentication
import SwiftUI

/// Whether the person holding the phone has shown they are its owner since the app was last
/// put away. A paired phone is a terminal on the computer, so it asks each time it is opened.
@MainActor @Observable final class Lock {
    private(set) var open = false
    private var asking = false

    func close() { open = false }

    /// Opens with nothing asked: there is no computer to reach yet.
    func pass() { open = true }

    /// Asks the system for the owner's face, finger or passcode. A phone with none of them set
    /// has nothing to ask with, and opens.
    func ask() async {
        guard !open, !asking else { return }
        asking = true
        defer { asking = false }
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

/// Shown in place of everything until the owner has unlocked.
struct LockedScreen: View {
    let lock: Lock

    var body: some View {
        ContentUnavailableView {
            Label("Northroom Is Locked", systemImage: "lock.fill")
        } actions: {
            Button("Unlock") { Task { await lock.ask() } }.foregroundStyle(.tint)
        }
    }
}
