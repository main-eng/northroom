import PhoneLink
import SwiftUI

/// The inbox. First a card for each session that needs an answer, with what it asks and Yes and
/// No; then the sessions at work; then, newest first, a row for each chat, each session that came
/// to something and each new file of the folders the person follows. A row not yet opened has a
/// dot and a heavier name. The pencil starts a chat with the agent.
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
                    NeedsCard(session: session) { path.append(session.id) }
                        .listRowInsets(EdgeInsets(top: 5, leading: 10, bottom: 5, trailing: 10))
                        .listRowSeparator(.hidden)
                }
                ForEach(working) { session in
                    Button { path.append(session.id) } label: { WorkingRow(session: session) }
                        .buttonStyle(.plain)
                        .edgeToEdge()
                }
                ForEach(rows) { row in
                    Button { open(row) } label: { label(row) }
                        .buttonStyle(.plain)
                        .edgeToEdge()
                        .swipeActions {
                            Button("Clear", systemImage: "trash", role: .destructive) { clear(row) }
                        }
                }
            }
            .listStyle(.plain)
            .overlay { if needing.isEmpty && working.isEmpty && rows.isEmpty { empty } }
            // The tab says where this is, so the bar has no title; back buttons still read it.
            .navigationTitle("Inbox")
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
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
                ToolbarItem(placement: .principal) { Text("").accessibilityHidden(true) }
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

extension View {
    /// A row whose rule runs the width of the screen; its words keep their own margin.
    fileprivate func edgeToEdge() -> some View {
        listRowInsets(EdgeInsets())
            .alignmentGuide(.listRowSeparatorLeading) { _ in 0 }
            .alignmentGuide(.listRowSeparatorTrailing) { $0.width }
    }
}

/// The frame every row shares: a mark, what it is called and when, and one line of its words.
private struct RowFrame<Mark: View>: View {
    let title: String
    let when: String
    let words: String
    /// Whether the name is heavy: a row not yet opened, or a session at work.
    var heavy = true
    @ViewBuilder let mark: Mark

    var body: some View {
        HStack(spacing: 10) {
            mark.frame(width: 10, height: 10)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(title).font(.body.weight(heavy ? .semibold : .regular)).lineLimit(1)
                    Spacer()
                    Text(when).font(.footnote).foregroundStyle(.secondary)
                }
                if !words.isEmpty {
                    Text(words).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 9)
        .contentShape(Rectangle())
    }
}

/// A session that waits on the person: what it asks, and the answers, given without opening it.
/// A touch anywhere else on the card opens the session.
private struct NeedsCard: View {
    let session: Session
    let open: () -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("\(Phone.title(of: session)) needs you")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.orange)
            if !asks.isEmpty { Text(asks).font(.headline).lineLimit(4) }
            HStack(spacing: 8) {
                Button { Task { await phone.answer(session.id, yes: true) } } label: {
                    Text("Yes").fontWeight(.semibold).frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                Button { Task { await phone.answer(session.id, yes: false) } } label: {
                    Text("No").fontWeight(.semibold).frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .foregroundStyle(.primary)
            }
            .controlSize(.large)
            .padding(.top, 10)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.orange.opacity(0.14), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
        .accessibilityAction(named: "Open", open)
    }

    /// What it asks, from a computer that says; otherwise what it says it is doing.
    private var asks: String {
        if let question = session.question, !question.isEmpty { return question }
        return session.doing
    }
}

/// A session at work.
private struct WorkingRow: View {
    let session: Session

    var body: some View {
        RowFrame(title: Phone.title(of: session), when: "Working", words: session.doing) {
            ProgressView().controlSize(.mini)
        }
    }
}

/// A chat: what was first asked, and the last answer.
private struct ChatRow: View {
    let chat: Chat

    var body: some View {
        RowFrame(
            title: chat.turns.first?.asked ?? "", when: chat.at.formatted(.dateTime.hour().minute()),
            words: chat.turns.last?.answer ?? "Thinking…", heavy: chat.waiting || !chat.read
        ) {
            if chat.waiting {
                ProgressView().controlSize(.mini)
            } else {
                Circle().fill(chat.read ? Color.clear : Color.accentColor)
            }
        }
    }
}

/// One row: a dot while it is unopened or needs the person, what it is called and when, and
/// what it came to with its first words.
private struct InboxRow: View {
    let note: Note
    /// The session the row is for, while it runs.
    let running: Session?

    var body: some View {
        RowFrame(
            title: title, when: note.at.formatted(.dateTime.hour().minute()), words: words,
            heavy: !note.read
        ) {
            Circle().fill(dot)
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
        case .file(let name, _, _): name
        }
    }

    /// What a session came to, then what it said; a file's first words, or its folder.
    private var words: String {
        switch note.what {
        case .file(_, _, let folder): return note.preview.isEmpty ? folder.last ?? "" : note.preview
        case .session(_, _, _, let said):
            let doing = running.map(\.doing).flatMap { $0.isEmpty ? nil : $0 } ?? said
            return doing.isEmpty ? state : "\(state). \(doing)"
        }
    }

    private var state: String {
        guard running != nil else { return "Ended" }
        switch activity {
        case .needsYou: return "Needs you"
        case .finished: return "Finished"
        case .working: return "Working"
        default: return "At its prompt"
        }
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
