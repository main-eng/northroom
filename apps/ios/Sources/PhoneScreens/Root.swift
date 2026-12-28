import PhoneLink
import SwiftUI

/// The whole app: the scan screen until a computer is paired, then the tabs of the person's bar
/// (`Bar`): its Home, the inbox, its files and what else they put there.
public struct Root: View {
    /// The tab in sight, by its id.
    @State private var tab = BarTab.home.id
    /// The files are open over the tabs, when they have none.
    @State private var files = false
    /// Where the bar of tabs stands.
    @State private var place = BarPlace()
    @State private var phone = Phone()
    @State private var lock = Lock()
    @Environment(\.scenePhase) private var phase

    public init() {}

    public var body: some View {
        Group {
            if phone.computer == nil {
                ScanScreen()
            } else {
                TabView(selection: $tab) {
                    ForEach(phone.bar.tabs) { tab in
                        screen(of: tab)
                            #if os(iOS)
                                .toolbar(.hidden, for: .tabBar)
                            #endif
                            .tag(tab.id)
                    }
                }
                .environment(\.barPlace, place)
                .overlay {
                    StandingBar(
                        bar: TabsBar(tabs: phone.bar.tabs, tab: $tab, waiting: phone.waiting) { place.again() },
                        place: place)
                }
                .overlay(alignment: .top) { CallPill() }
                .onChange(of: phone.bar.tabs.map(\.id)) { _, ids in
                    if !ids.contains(tab) { tab = BarTab.home.id }
                }
                // The lock's window is over this, from a moment after the app starts.
                .opacity(lock.open ? 1 : 0)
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
        .onChange(of: phone.looks, initial: true) { _, looks in lock.looks = looks }
        .onChange(of: Notices.shared.tapped, initial: true) { _, session in
            guard session != nil else { return }
            closeSheets()
            tab = BarTab.inbox.id
        }
        // The system camera opens a scanned pairing link here too.
        .onOpenURL { url in Task { await phone.opened(link: url.absoluteString) } }
        .onChange(of: phone.offered) { _, offered in if offered != nil { closeSheets() } }
        .alert("Connect to another computer?", isPresented: asking, presenting: phone.offered) { _ in
            Button("Connect", role: .destructive) { Task { await phone.answer(offered: true) } }
            Button("Cancel", role: .cancel) { Task { await phone.answer(offered: false) } }
        } message: { offered in
            Text(
                "A link wants this phone to connect to \(offered.name.isEmpty ? "a computer" : "“\(offered.name)”") and forget \(phone.computer?.name ?? "this one"). Connect only if you just scanned a code on your own computer."
            )
        }
        .overlay {
            if phone.pairing, phone.computer != nil {
                ProgressView("Pairing").padding(24).background(.regularMaterial, in: .rect(cornerRadius: 16))
            }
        }
        .alert("Couldn't connect", isPresented: notPaired) {
            Button("OK") { phone.notice = nil }
        } message: {
            Text(phone.notice ?? "")
        }
        .task(id: phase) {
            switch phase {
            case .active:
                if phone.computer == nil { lock.pass() }
                Task { await Notices.shared.seen() }
                if lock.lets { Task { await phone.wake() } }
                if !lock.asked { await lock.ask() }
            case .background: await phone.rest()
            default: break
            }
        }
        #if canImport(UIKit)
            .onReceive(
                NotificationCenter.default.publisher(for: UIApplication.didEnterBackgroundNotification)
            ) { _ in if phone.computer != nil { lock.close() } }
        #endif
        .onChange(of: lock.open) { _, open in
            if open { Task { await phone.wake() } }
        }
        // The computer is reached while the system looks for the owner's face, so what waits under the
        // lock is there as it opens, and let go when the owner was not shown.
        .onChange(of: lock.lets) { _, lets in
            Task { if lets { await phone.wake() } else { await phone.rest() } }
        }
    }

    /// Closes what is open over the tabs, whichever screen opened it (`givesWay`): what comes from
    /// outside the app is shown in them, or over them alone.
    private func closeSheets() {
        files = false
        phone.timesCalled += 1
    }

    /// Whether the person is asked about an `offered` computer: behind the lock, not before it.
    private var asking: Binding<Bool> {
        Binding { phone.offered != nil && lock.open } set: { _ in }
    }

    /// Whether the person is told that the computer `offered` did not take this one's place.
    private var notPaired: Binding<Bool> {
        Binding { phone.notice != nil && phone.computer != nil && lock.open } set: { _ in }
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

extension View {
    /// A sheet's content, or a cover's, that closes when something comes from outside the app.
    func givesWay() -> some View { modifier(GivesWay()) }
}

private struct GivesWay: ViewModifier {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss

    func body(content: Content) -> some View {
        content.onChange(of: phone.timesCalled) { dismiss() }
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
