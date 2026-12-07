import PhoneLink
import SwiftUI

/// The inbox, as a mailbox. First the sessions that need an answer, which can be given on the
/// row; then the ones at work; then, newest first, a row for each chat, each session that came to
/// something and each new file of the folders the person follows. A row not yet opened has a
/// dot. The pencil starts a chat with the agent.
struct InboxScreen: View {
    @Environment(Phone.self) private var phone
    /// The session, chat or file on screen, when one is.
    @State private var path = NavigationPath()
    @State private var asking = false
    @State private var choosingAgent = false
    @State private var agentTyped = ""

    /// A place the inbox leads to that is not a session, a chat or a file.
    private enum Place: Hashable { case sessions }

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(needing) { session in
                    NeedsRow(session: session) { path.append(session.id) }
                }
                ForEach(working) { session in
                    Button { path.append(session.id) } label: { WorkingRow(session: session) }
                        .buttonStyle(.plain)
                }
                ForEach(rows) { row in
                    Button { open(row) } label: { label(row) }
                        .buttonStyle(.plain)
                        .swipeActions {
                            Button("Clear", systemImage: "trash", role: .destructive) { clear(row) }
                        }
                }
            }
            .listStyle(.plain)
            .overlay { if needing.isEmpty && working.isEmpty && rows.isEmpty { empty } }
            .navigationTitle("Inbox")
            .navigationDestination(for: String.self) { SessionScreen(session: $0) }
            // A tapped notice opens its session.
            .task(id: Notices.shared.tapped) {
                guard let session = Notices.shared.tapped else { return }
                Notices.shared.tapped = nil
                path = NavigationPath([session])
            }
            .navigationDestination(for: Item.self) { FileScreen(item: $0) }
            .navigationDestination(for: UUID.self) { ChatScreen(chat: $0) }
            .navigationDestination(for: Report.self) { report in
                ReportScreen(report: report) { path.append($0) }
            }
            .navigationDestination(for: Place.self) { _ in SessionsScreen() }
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    Button("New Chat", systemImage: "square.and.pencil") {
                        path.append(phone.newChat())
                    }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("New Session", systemImage: "plus.rectangle") { asking = true }
                        .disabled(phone.state != .connected)
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("All Sessions", systemImage: "terminal") { path.append(Place.sessions) }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("Agent: \(phone.agent)", systemImage: "gearshape") {
                        agentTyped = phone.agent
                        choosingAgent = true
                    }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("Clear Inbox", systemImage: "trash", role: .destructive) {
                        phone.clearNotes()
                    }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("Forget This Computer", systemImage: "xmark.circle", role: .destructive) {
                        Task { await phone.forget() }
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
            // A terminal started from the sessions list opens.
            .onChange(of: phone.started) { _, started in
                guard let started else { return }
                path.append(started)
                phone.openedStarted()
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
                "Ask your agent anything with the pencil. Sessions that need you, and new files in the folders you star in Files, show here."
            )
        }
    }

    private var needing: [Session] { phone.running.filter { $0.activity == .needsYou } }
    private var working: [Session] { phone.running.filter { $0.activity == .working } }

    /// A row below the sessions: a chat, or a note of a session or a file.
    private enum Row: Identifiable {
        case chat(Chat)
        case note(Note)

        var id: UUID {
            switch self {
            case .chat(let chat): chat.id
            case .note(let note): note.id
            }
        }

        var at: Date {
            switch self {
            case .chat(let chat): chat.at
            case .note(let note): note.at
            }
        }
    }

    /// The chats that have a turn and the notes, newest first. A session listed above has no
    /// second row here.
    private var rows: [Row] {
        let above = Set((needing + working).map(\.id))
        let notes = phone.notes.filter { note in note.session.map { !above.contains($0) } ?? true }
        let chats = phone.chats.filter { !$0.turns.isEmpty }
        return (notes.map(Row.note) + chats.map(Row.chat)).sorted { $0.at > $1.at }
    }

    @ViewBuilder private func label(_ row: Row) -> some View {
        switch row {
        case .chat(let chat): ChatRow(chat: chat)
        case .note(let note): InboxRow(note: note, running: running(note))
        }
    }

    /// The session a row is for, while it runs.
    private func running(_ note: Note) -> Session? {
        phone.running.first { $0.id == note.session }
    }

    private func clear(_ row: Row) {
        switch row {
        case .chat(let chat): phone.clearChat(chat.id)
        case .note(let note): phone.clear(note.id)
        }
    }

    private func open(_ row: Row) {
        switch row {
        case .chat(let chat): path.append(chat.id)
        case .note(let note): open(note)
        }
    }

    private func open(_ note: Note) {
        phone.read(note.id)
        switch note.what {
        case .session(let id, _, _, _):
            if running(note) != nil { path.append(id) }
        case .file(let name, _, let folder):
            Task {
                guard let item = await phone.file(named: name, in: folder) else { return }
                let from = (folder + [item.fileName]).joined(separator: "/")
                path.append(Report(item: item, path: from))
            }
        }
    }
}

/// The frame every row shares: a mark, who it is from and when, what it came to, its first
/// words, and anything under them.
private struct RowFrame<Mark: View, Under: View>: View {
    let title: String
    let when: String
    let subject: String
    let words: String
    @ViewBuilder let mark: Mark
    @ViewBuilder let under: Under

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            mark.frame(width: 12, height: 12).padding(.top, 5)
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(title).font(.headline).lineLimit(1)
                    Spacer()
                    Text(when).font(.subheadline).foregroundStyle(.secondary)
                }
                if !subject.isEmpty { Text(subject).font(.subheadline).lineLimit(1) }
                if !words.isEmpty {
                    Text(words).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                }
                under
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
    }
}

/// A session that waits on the person: what it asks, and the answers, given without opening it.
private struct NeedsRow: View {
    let session: Session
    let open: () -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        RowFrame(
            title: Phone.title(of: session), when: "Now", subject: "Needs you", words: session.doing
        ) {
            Circle().fill(.orange).frame(width: 10, height: 10)
        } under: {
            HStack(spacing: 8) {
                Button { Task { await phone.answer(session.id, yes: true) } } label: {
                    Text("Yes").frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                Button { Task { await phone.answer(session.id, yes: false) } } label: {
                    Text("No").frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                Button(action: open) { Text("Open").frame(maxWidth: .infinity) }
                    .buttonStyle(.bordered)
            }
            .padding(.top, 6)
        }
    }
}

/// A session at work.
private struct WorkingRow: View {
    let session: Session

    var body: some View {
        RowFrame(
            title: Phone.title(of: session), when: "Working", subject: "", words: session.doing
        ) {
            ProgressView().controlSize(.mini)
        } under: {
            EmptyView()
        }
    }
}

/// A chat: what was first asked, and the last answer.
private struct ChatRow: View {
    let chat: Chat

    var body: some View {
        RowFrame(
            title: chat.turns.first?.asked ?? "", when: chat.at.formatted(.dateTime.hour().minute()),
            subject: "", words: chat.turns.last?.answer ?? "Thinking…"
        ) {
            if chat.waiting {
                ProgressView().controlSize(.mini)
            } else {
                Circle().fill(chat.read ? Color.clear : Color.accentColor).frame(width: 10, height: 10)
            }
        } under: {
            EmptyView()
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
        RowFrame(
            title: title, when: note.at.formatted(.dateTime.hour().minute()), subject: subject,
            words: words
        ) {
            Circle().fill(dot).frame(width: 10, height: 10)
        } under: {
            EmptyView()
        }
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

/// A new session: what to ask the agent to do and the folder it works in. It runs in a terminal,
/// asks before it changes anything, and has its own row.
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
            .navigationTitle("New Session")
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Start") {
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
