import PhoneLink
import SwiftUI

/// One thread with the computer, as a conversation: what the person asked their agent for, the
/// sessions that started, came to need them or finished, and the new files of the folders they
/// follow. The field at the bottom asks for something.
struct InboxScreen: View {
    @Environment(Phone.self) private var phone
    /// The session or file on screen, when one is.
    @State private var path = NavigationPath()
    @State private var prompt = ""
    /// Where an ask runs; `nil` is the top of the drive.
    @State private var folder: Item?
    @State private var choosingAgent = false
    @State private var agentTyped = ""

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView {
                LazyVStack(spacing: 10) {
                    ForEach(phone.notes) { note in row(for: note) }
                }
                .padding(.horizontal, 14).padding(.vertical, 10)
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .overlay { if phone.notes.isEmpty { empty } }
            .safeAreaInset(edge: .bottom, spacing: 0) { field }
            .navigationTitle(phone.computer?.name ?? "Inbox")
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .navigationDestination(for: String.self) { SessionScreen(session: $0) }
            .navigationDestination(for: Item.self) { FileScreen(item: $0) }
            .toolbar { Menu { more } label: { Label("More", systemImage: "ellipsis.circle") } }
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
            .task(id: phone.state) {
                await phone.list(folder: nil)
                await phone.checkFollowed()
            }
            .refreshable { await phone.checkFollowed() }
        }
    }

    private var empty: some View {
        ContentUnavailableView {
            Label("Nothing yet", systemImage: "tray")
        } description: {
            Text(
                "Ask your agent for something below. Sessions that need you, and new files in the folders you star in Files, show here."
            )
        }
    }

    @ViewBuilder private var more: some View {
        Button("Agent: \(phone.agent)", systemImage: "terminal") {
            agentTyped = phone.agent
            choosingAgent = true
        }
        Button("Clear Inbox", systemImage: "trash", role: .destructive) { phone.clearNotes() }
    }

    // MARK: The thread

    @ViewBuilder private func row(for note: Note) -> some View {
        switch note.what {
        case .asked(let text, let folder):
            VStack(alignment: .trailing, spacing: 2) {
                Text(text)
                    .padding(.horizontal, 14).padding(.vertical, 9)
                    .foregroundStyle(.white)
                    .background(.tint, in: RoundedRectangle(cornerRadius: 18))
                if let folder { Text(folder).font(.caption2).foregroundStyle(.secondary) }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.leading, 48)
        case .session(let id, let name, let activity, let doing):
            let runs = phone.sessions.contains { $0.id == id }
            received(note) {
                Button {
                    path.append(id)
                } label: {
                    card(
                        symbol: "terminal", title: name,
                        detail: InboxScreen.words(for: activity, doing: doing, runs: runs),
                        opens: runs)
                }
                .disabled(!runs)
            }
        case .file(let name, let kind, let folder):
            received(note) {
                Button {
                    Task {
                        if let item = await phone.file(named: name, in: folder) { path.append(item) }
                    }
                } label: {
                    card(
                        symbol: InboxScreen.symbol(for: kind), title: name,
                        detail: "New in " + (folder.last ?? ""), opens: true)
                }
                .disabled(phone.state != .connected)
            }
        }
    }

    /// A bubble from the computer's side, with the time under it.
    private func received(_ note: Note, @ViewBuilder _ bubble: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            bubble().buttonStyle(.plain)
            Text(note.at, format: .dateTime.weekday(.abbreviated).hour().minute())
                .font(.caption2).foregroundStyle(.secondary).padding(.leading, 6)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.trailing, 48)
    }

    private func card(symbol: String, title: String, detail: String, opens: Bool) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundStyle(.secondary).frame(width: 22)
            VStack(alignment: .leading, spacing: 1) {
                Text(title).lineLimit(1)
                Text(detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
            }
            if opens { Image(systemName: "chevron.right").font(.footnote).foregroundStyle(.tertiary) }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(.fill.tertiary, in: RoundedRectangle(cornerRadius: 18))
    }

    static func words(for activity: Activity, doing: String, runs: Bool) -> String {
        let state =
            switch activity {
            case .needsYou: "Needs you"
            case .finished: "Finished"
            default: "Started"
            }
        if !runs { return state + ". It has ended." }
        return doing.isEmpty ? state : state + ": " + doing
    }

    static func symbol(for kind: String) -> String {
        switch kind {
        case "page": "doc.text"
        case "image": "photo"
        case "video": "film"
        case "audio": "waveform"
        default: "doc"
        }
    }

    // MARK: Asking

    /// What to ask, where, and the button that sends it.
    private var field: some View {
        HStack(spacing: 8) {
            Menu {
                Picker("Where", selection: $folder) {
                    Text("Whole drive").tag(Item?.none)
                    ForEach(spaces) { space in Text(space.name).tag(Item?.some(space)) }
                }
            } label: {
                Image(systemName: folder == nil ? "folder" : "folder.fill").font(.title3)
            }
            .accessibilityLabel("Where: \(folder?.name ?? "Whole drive")")
            TextField("Ask \(phone.agent)", text: $prompt, axis: .vertical)
                .lineLimit(1...5)
                .padding(.horizontal, 14).padding(.vertical, 9)
                .background(.fill.tertiary, in: RoundedRectangle(cornerRadius: 20))
                .accessibilityIdentifier("Ask")
            Button {
                let asked = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
                prompt = ""
                Task { await phone.ask(asked, in: folder) }
            } label: {
                Image(systemName: "arrow.up.circle.fill").font(.title)
            }
            .accessibilityLabel("Send")
            .disabled(
                prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    || phone.state != .connected)
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
        .background(.bar)
    }

    /// The folders at the top of the drive, which an ask can run in.
    private var spaces: [Item] {
        if case .listed(_, let items) = phone.folders[Phone.top] {
            items.filter(\.isFolder)
        } else {
            []
        }
    }
}
