import PhoneLink
import SwiftUI

/// The computer's drive, a folder at a time, from the top.
struct FilesScreen: View {
    /// It is open over another screen, and closes.
    var closes = false
    @Environment(\.dismiss) private var dismiss
    @State private var path = NavigationPath()
    @State private var asking: Item?
    @State private var sharing: Item?

    var body: some View {
        NavigationStack(path: $path) {
            FolderScreen(folder: nil, asking: $asking, sharing: $sharing)
                // The tab says where this is, so the top has no bar unless it closes.
                .modifier(Barless(on: !closes))
                .toolbar {
                    if closes {
                        ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                    }
                }
                .navigationDestination(for: String.self) { SessionScreen(session: $0) }
                .navigationDestination(for: Item.self) { item in
                    if item.isFolder {
                        FolderScreen(folder: item, asking: $asking, sharing: $sharing)
                    } else {
                        FileScreen(item: item)
                    }
                }
        }
        .sheet(item: $asking) { item in
            Compose(about: item) { session in
                asking = nil
                path.append(session)
            }
        }
        .sheet(item: $sharing) { ShareSheet(item: $0) }
    }
}

/// One folder's files and folders, in the drive's order.
private struct FolderScreen: View {
    /// `nil` is the top of the drive.
    let folder: Item?
    @Binding var asking: Item?
    @Binding var sharing: Item?
    @Environment(Phone.self) private var phone

    var body: some View {
        let listed = phone.folders[folder?.id ?? Phone.top]
        List(items(of: listed).filter { $0.kind != "terminal" }) { item in
            NavigationLink(value: item) { ItemRow(item: item) }
                .skinnedRows(raised: true)
                .contextMenu {
                    if !item.isFolder {
                        Button("Ask about this", systemImage: "text.bubble") { asking = item }
                        Button("Share", systemImage: "square.and.arrow.up") { sharing = item }
                    }
                }
        }
        .onGround()
        .overlay { note(for: listed) }
        .navigationTitle(title(of: listed))
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
        .task(id: phone.state) { await phone.list(folder: folder?.id) }
        .refreshable { await phone.list(folder: folder?.id) }
    }

    private func items(of listed: Phone.Folder?) -> [Item] {
        if case .listed(_, let items) = listed { items } else { [] }
    }

    /// The folder's name as it is now. The top has none to say: back buttons read the tab's.
    private func title(of listed: Phone.Folder?) -> String {
        guard let folder else { return "Files" }
        if case .listed(let name, _) = listed { return name }
        return folder.name
    }

    @ViewBuilder private func note(for listed: Phone.Folder?) -> some View {
        if phone.state != .connected {
            Reaching()
        } else {
            switch listed {
            case nil: ProgressView()
            case .gone:
                ContentUnavailableView("This folder is gone", systemImage: "folder.badge.questionmark")
            case .listed(_, let items) where items.isEmpty:
                ContentUnavailableView("Nothing here", systemImage: "folder")
            case .listed: EmptyView()
            }
        }
    }
}

struct ItemRow: View {
    let item: Item

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol).frame(width: 24).foregroundStyle(.secondary)
            Text(item.name).lineLimit(1)
            Spacer()
        }
    }

    private var symbol: String {
        switch item.kind {
        case "folder": "folder"
        case "page": "doc.text"
        case "terminal": "terminal"
        case "image": "photo"
        case "video": "film"
        case "audio": "waveform"
        default: "doc"
        }
    }
}

/// Brings a file here and hands the copy to the system's own sheet for sending it on.
private struct ShareSheet: View {
    let item: Item
    @Environment(Phone.self) private var phone

    var body: some View {
        Group {
            switch phone.fetches[item.id] {
            case .ready(let url):
                #if os(iOS)
                    SystemShare(url: url)
                #else
                    ShareLink(item: url)
                #endif
            case .failed:
                ContentUnavailableView("Can't read this file", systemImage: "exclamationmark.triangle")
            case .fetching(let received, let size):
                ProgressView(value: Double(received), total: Double(max(size, received, 1))).padding(40)
            case nil: ProgressView()
            }
        }
        .presentationDetents([.medium, .large])
        .task { phone.fetch(item) }
        .onDisappear { phone.discard(item.id) }
    }
}

#if os(iOS)
    private struct SystemShare: UIViewControllerRepresentable {
        let url: URL

        func makeUIViewController(context: Context) -> UIActivityViewController {
            UIActivityViewController(activityItems: [url], applicationActivities: nil)
        }

        func updateUIViewController(_ sheet: UIActivityViewController, context: Context) {}
    }
#endif

/// Takes the bar off the top of a screen whose tab says where it is. What scrolls by does not run
/// into the clock: it goes under the ground it scrolls over.
struct Barless: ViewModifier {
    var on = true
    /// Whether anything is under the clock, on a screen whose ground is the open painting.
    var covers = true

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if on { ClockGround().opacity(covers ? 1 : 0).animation(.easeInOut(duration: 0.2), value: covers) }
            }
            #if os(iOS)
                .toolbar(on ? .hidden : .automatic, for: .navigationBar)
            #endif
    }
}
