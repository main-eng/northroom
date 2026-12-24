import PhoneLink
import SwiftUI

/// The whole app: the scan screen until a computer is paired, then the inbox and its files.
public struct Root: View {
    @State private var tab = 0
    @State private var phone = Phone()
    @State private var lock = Lock()
    @Environment(\.scenePhase) private var phase

    public init() {}

    public var body: some View {
        Group {
            if phone.computer == nil {
                ScanScreen()
            } else if !lock.open {
                LockedScreen(lock: lock)
            } else {
                TabView(selection: $tab) {
                    InboxScreen().tabItem { Label("Inbox", systemImage: "tray") }
                        .badge(phone.waiting).tag(0)
                    FilesScreen().tabItem { Label("Files", systemImage: "folder") }.tag(1)
                }
            }
        }
        .modifier(Skinned(looks: phone.looks))
        .environment(phone)
        .onChange(of: Notices.shared.tapped, initial: true) { _, session in
            if session != nil { tab = 0 }
        }
        // The system camera opens a scanned pairing link here too.
        .onOpenURL { url in Task { await phone.pair(link: url.absoluteString) } }
        .task(id: phase) {
            switch phase {
            case .active:
                // The system's own prompt makes the app inactive and active again, so the
                // connection waits on the lock opening, below, not on this running to its end.
                if phone.computer == nil { lock.pass() }
                Task { await Notices.shared.seen() }
                if lock.open { await phone.wake() } else { await lock.ask() }
            case .background:
                lock.close()
                await phone.rest()
            default: break
            }
        }
        .onChange(of: lock.open) { _, open in
            if open { Task { await phone.wake() } }
        }
    }
}

/// Shown over a screen while the computer is not connected.
struct Reaching: View {
    @Environment(Phone.self) private var phone

    var body: some View {
        let name = phone.computer?.name ?? "the computer"
        if phone.state == .connecting {
            ProgressView("Connecting to \(name)")
        } else if phone.state == .unreachable {
            ContentUnavailableView {
                Label("Can't reach \(name)", systemImage: "wifi.slash")
            } description: {
                Text("Northroom has to be open on it.")
            } actions: {
                Button("Try Again") { Task { await phone.wake() } }
            }
        }
    }
}
