import PhoneLink
import SwiftUI

/// The whole app: the scan screen until a computer is paired, then the tabs of the person's bar
/// (`Bar`): its Home, the inbox, its files and what else they put there.
public struct Root: View {
    /// The tab in sight, by its id.
    @State private var tab = BarTab.home.id
    /// The files are open over the tabs, when they have none.
    @State private var files = false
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
                    ForEach(phone.bar.tabs) { tab in
                        screen(of: tab)
                            .tabItem { Label(tab.title, systemImage: tab.icon) }
                            .badge(tab.what == .inbox ? phone.waiting : 0)
                            .tag(tab.id)
                    }
                }
                .onChange(of: phone.bar.tabs.map(\.id)) { _, ids in
                    if !ids.contains(tab) { tab = BarTab.home.id }
                }
                #if os(iOS)
                    .fullScreenCover(isPresented: $files) { FilesScreen(closes: true) }
                #else
                    .sheet(isPresented: $files) { FilesScreen(closes: true) }
                #endif
            }
        }
        .modifier(Skinned(phone: phone))
        .environment(phone)
        .preferredColorScheme(phone.looks?.mode.flatMap { ["light": .light, "dark": .dark][$0] })
        .onChange(of: Notices.shared.tapped, initial: true) { _, session in
            guard session != nil else { return }
            // Files may be open over the tabs.
            (tab, files) = (BarTab.inbox.id, false)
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

    @ViewBuilder private func screen(of tab: BarTab) -> some View {
        switch tab.what {
        case .home, .page: HomeScreen(tab: tab) { files = true }
        case .inbox: InboxScreen()
        case .files: FilesScreen()
        case .file(let path):
            NavigationStack { LinkedScreen(file: LinkedFile(path: path), inTab: true) }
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
                Button("Try Again") { Task { await phone.wake() } }.foregroundStyle(.tint)
            }
        }
    }
}
