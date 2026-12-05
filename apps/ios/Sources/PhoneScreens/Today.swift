import PhoneLink
import SwiftUI

/// What is new since the person last looked: a box to ask the agent for something, the
/// sessions waiting on them, and the newest files of the folders they follow.
struct TodayScreen: View {
    @Environment(Phone.self) private var phone
    /// The session or file on screen, when one is.
    @State private var path = NavigationPath()
    @State private var prompt = ""
    /// Where an ask runs; `nil` is the top of the drive.
    @State private var folder: Item?
    @State private var choosingAgent = false
    @State private var agentTyped = ""

    /// How many of a followed folder's files are shown.
    private static let filesShown = 3

    var body: some View {
        NavigationStack(path: $path) {
            List {
                Section { ask }
                if !waiting.isEmpty {
                    Section("Waiting on you") {
                        ForEach(waiting) { session in
                            NavigationLink(value: session.id) { SessionRow(session: session) }
                        }
                    }
                }
                ForEach(phone.followed) { followed in
                    Section(followed.name) { newest(in: followed) }
                }
                if phone.followed.isEmpty {
                    Section {
                        Text("Follow a folder in Files with its star, and its newest files show here.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                }
            }
            .overlay { if phone.state != .connected { Reaching() } }
            .navigationTitle("Today")
            .navigationDestination(for: String.self) { SessionScreen(session: $0) }
            .navigationDestination(for: Item.self) { FileScreen(item: $0) }
            .toolbar {
                Menu {
                    Button("Agent: \(phone.agent)") {
                        agentTyped = phone.agent
                        choosingAgent = true
                    }
                } label: {
                    Label("More", systemImage: "ellipsis.circle")
                }
            }
            .alert("The command that starts your agent", isPresented: $choosingAgent) {
                TextField("claude", text: $agentTyped)
                    #if os(iOS)
                        .textInputAutocapitalization(.never)
                    #endif
                    .autocorrectionDisabled()
                Button("Cancel", role: .cancel) {}
                Button("Save") {
                    let typed = agentTyped.trimmingCharacters(in: .whitespaces)
                    if !typed.isEmpty { phone.agent = typed }
                }
            }
            .task(id: phone.state) { await refresh() }
            .refreshable { await refresh() }
            .onChange(of: phone.asked) { _, asked in
                guard let asked else { return }
                path.append(asked)
                phone.openedAsked()
            }
        }
    }

    /// The box: what to ask, where, and the button that sends it.
    private var ask: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField("Ask \(phone.agent) to do something", text: $prompt, axis: .vertical)
                .lineLimit(1...6)
                .accessibilityIdentifier("Ask")
            HStack {
                Menu {
                    Button("Whole drive") { folder = nil }
                    ForEach(spaces) { space in
                        Button(space.name) { folder = space }
                    }
                } label: {
                    Label(folder?.name ?? "Whole drive", systemImage: "folder").font(.subheadline)
                }
                Spacer()
                Button {
                    let asked = prompt
                    prompt = ""
                    Task { await phone.ask(asked, in: folder?.id) }
                } label: {
                    Image(systemName: "arrow.up.circle.fill").font(.title2)
                }
                .accessibilityLabel("Send")
                .disabled(
                    prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        || phone.state != .connected)
            }
            // Each is its own button, not the row's.
            .buttonStyle(.borderless)
        }
    }

    /// The sessions that asked something or finished.
    private var waiting: [Session] {
        phone.sessions.filter { $0.activity == .needsYou || $0.activity == .finished }
    }

    /// The folders at the top of the drive, which an ask can run in.
    private var spaces: [Item] {
        if case .listed(_, let items) = phone.folders[Phone.top] {
            items.filter(\.isFolder)
        } else {
            []
        }
    }

    @ViewBuilder private func newest(in followed: Followed) -> some View {
        switch phone.folders[followed.id] {
        case nil: ProgressView()
        case .gone:
            Button("This folder is gone. Stop following it.") {
                phone.toggleFollow(followed.id, name: followed.name)
            }
        case .listed(_, let items):
            let files = TodayScreen.newest(of: items)
            if files.isEmpty {
                Text("Nothing here yet").foregroundStyle(.secondary)
            }
            ForEach(files) { file in
                NavigationLink(value: file) { ItemRow(item: file) }
            }
        }
    }

    /// The files to show of a folder's items: the last by name first, so the newest of files
    /// named by their date. The computer does not say when a file changed.
    static func newest(of items: [Item]) -> [Item] {
        items.filter { !$0.isFolder && $0.kind != "terminal" }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedDescending }
            .prefix(filesShown).map { $0 }
    }

    private func refresh() async {
        await phone.list(folder: nil)
        for followed in phone.followed { await phone.list(folder: followed.id) }
    }
}
