import PhoneLink
import SwiftUI

/// The inbox, as a mailbox: a row for each session that started for an ask, came to need the
/// person or finished, and a row for each new file of the folders they follow, the newest
/// first. A row not yet opened has a dot. The pencil asks the agent for something.
struct InboxScreen: View {
    @Environment(Phone.self) private var phone
    /// The session or file on screen, when one is.
    @State private var path = NavigationPath()
    @State private var asking = false
    @State private var choosingAgent = false
    @State private var agentTyped = ""

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(phone.notes.reversed()) { note in
                    Button {
                        open(note)
                    } label: {
                        InboxRow(note: note, running: running(note))
                    }
                    .buttonStyle(.plain)
                    .swipeActions {
                        Button("Clear", systemImage: "trash", role: .destructive) {
                            phone.clear(note.id)
                        }
                    }
                }
            }
            .listStyle(.plain)
            .overlay { if phone.notes.isEmpty { empty } }
            .navigationTitle("Inbox")
            .navigationDestination(for: String.self) { SessionScreen(session: $0) }
            .navigationDestination(for: Item.self) { FileScreen(item: $0) }
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    Button("New Ask", systemImage: "square.and.pencil") { asking = true }
                        .disabled(phone.state != .connected)
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("Agent: \(phone.agent)", systemImage: "terminal") {
                        agentTyped = phone.agent
                        choosingAgent = true
                    }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("Clear Inbox", systemImage: "trash", role: .destructive) {
                        phone.clearNotes()
                    }
                }
            }
            .sheet(isPresented: $asking) { AskSheet() }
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
            .task(id: phone.state) { await phone.checkFollowed() }
            .refreshable { await phone.checkFollowed() }
        }
    }

    private var empty: some View {
        ContentUnavailableView {
            Label("Nothing yet", systemImage: "tray")
        } description: {
            Text(
                "Ask your agent for something with the pencil. Sessions that need you, and new files in the folders you star in Files, show here."
            )
        }
    }

    /// The session a row is for, while it runs.
    private func running(_ note: Note) -> Session? {
        phone.sessions.first { $0.id == note.session }
    }

    private func open(_ note: Note) {
        phone.read(note.id)
        switch note.what {
        case .session(let id, _, _, _):
            if running(note) != nil { path.append(id) }
        case .file(let name, _, let folder):
            Task {
                if let item = await phone.file(named: name, in: folder) { path.append(item) }
            }
        }
    }
}

/// One row: a dot while it is unopened or needs the person, who it is from and when, what it
/// came to, and its first words.
private struct InboxRow: View {
    let note: Note
    /// The session the row is for, while it runs.
    let running: Session?

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Circle().fill(dot).frame(width: 10, height: 10).padding(.top, 6)
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(title).font(.headline).lineLimit(1)
                    Spacer()
                    Text(note.at, format: .dateTime.hour().minute())
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                Text(subject).font(.subheadline).lineLimit(1)
                if !words.isEmpty {
                    Text(words).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                }
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }

    /// What the session is at now while it runs, or what the row last heard of it.
    private var activity: Activity? {
        if let running { return running.activity }
        if case .session(_, _, let activity, _) = note.what { return activity }
        return nil
    }

    private var dot: Color {
        if running?.activity == .needsYou { return .orange }
        return note.read ? .clear : .accentColor
    }

    private var title: String {
        switch note.what {
        case .session(_, let name, _, _): name
        case .file(_, _, let folder): folder.last ?? ""
        }
    }

    private var subject: String {
        switch note.what {
        case .file(let name, _, _): return name
        case .session:
            guard running != nil else { return "Ended" }
            switch activity {
            case .needsYou: return "Needs you"
            case .finished: return "Finished"
            case .working: return "Working"
            default: return "At its prompt"
            }
        }
    }

    private var words: String {
        if let doing = running?.doing, !doing.isEmpty { return doing }
        if case .session(_, _, _, let doing) = note.what { return doing }
        return note.preview
    }
}

/// A new ask, written as a message is: what to ask and where it runs.
private struct AskSheet: View {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var prompt = ""
    /// Where the ask runs; `nil` is the top of the drive.
    @State private var folder: Item?
    @FocusState private var writing: Bool

    var body: some View {
        NavigationStack {
            Form {
                Picker("In", selection: $folder) {
                    Text("Whole drive").tag(Item?.none)
                    ForEach(spaces) { space in Text(space.name).tag(Item?.some(space)) }
                }
                TextField("Ask \(phone.agent) to do something", text: $prompt, axis: .vertical)
                    .lineLimit(6...12)
                    .focused($writing)
                    .accessibilityIdentifier("Ask")
            }
            .navigationTitle("New Ask")
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Send") {
                        let asked = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
                        Task { await phone.ask(asked, in: folder) }
                        dismiss()
                    }
                    .disabled(prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .task {
                writing = true
                await phone.list(folder: nil)
            }
        }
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
