import PhoneLink
import SwiftUI

/// The inbox. First the sessions that need an answer, then the sessions at work; then, newest first, a row for each chat, each session that came
/// to something and each new file of the folders the person follows. A row not yet opened has a
/// dot and a heavier name. The pencil starts a conversation.
struct InboxScreen: View {
    /// It is open over another screen, and closes.
    var closes = false
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    /// The session, chat or file on screen, when one is.
    @State private var path = NavigationPath()
    @State private var settings = false
    @State private var composing = false
    // Clearing a row never stops the session. Show it again on new activity.
    @State private var hiddenSessions = Set<String>()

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
                ForEach(remaining) { session in
                    Button { path.append(session.id) } label: {
                        SessionRow(session: session).padding(.horizontal, 16).padding(.vertical, 10)
                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).edgeToEdge()
                    .swipeActions {
                        Button("Hide", systemImage: "eye.slash") { hiddenSessions.insert(session.id) }
                    }
                }
            }
            .listStyle(.plain)
            .overlay { if needing.isEmpty && working.isEmpty && remaining.isEmpty && rows.isEmpty { empty } }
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
            .toolbar {
                ToolbarItem(placement: .principal) { Text("").accessibilityHidden(true) }
                if closes {
                    ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                }
                ToolbarItem(placement: .primaryAction) {
                    Button("Compose", systemImage: "square.and.pencil") { composing = true }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("Settings", systemImage: "gearshape") { settings = true }
                }
                if !hiddenSessions.isEmpty {
                    ToolbarItem(placement: .secondaryAction) {
                        Button("Show hidden sessions", systemImage: "eye") { hiddenSessions.removeAll() }
                    }
                }
                ToolbarItem(placement: .secondaryAction) {
                    Button("New Terminal", systemImage: "terminal") { Task { await phone.start() } }
                        .disabled(phone.starting || phone.state != .connected)
                }
            }
            .sheet(isPresented: $settings) { PhoneSettings() }
            .sheet(isPresented: $composing) {
                Compose { destination in
                    composing = false
                    switch destination {
                    case .session(let id): path.append(id)
                    case .chat(let id): path.append(id)
                    }
                }
            }
            .onChange(of: phone.running) { _, sessions in
                guard !hiddenSessions.isEmpty else { return }
                let quiet = sessions.filter { $0.activity == .idle || $0.activity == .finished }
                hiddenSessions.formIntersection(quiet.map(\.id))
            }
            // A terminal started from the overflow menu opens.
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
            Label("Your inbox is clear", systemImage: "tray")
        } description: {
            Text(
                "Start a conversation or follow a folder in Files to see new work here."
            )
        } actions: {
            Button("New conversation") { composing = true }.buttonStyle(.borderedProminent)
        }
    }

    private var remaining: [Session] {
        let listed = hiddenSessions.union(phone.notes.compactMap(\.session))
        return phone.running.filter { ($0.activity == .idle || $0.activity == .finished) && !listed.contains($0.id) }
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
        case .note(let note):
            if let session = running(note) { hiddenSessions.insert(session.id) }
            phone.clear(note.id)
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

/// A session that needs the person. What its agent asks is answered on the card with every
/// choice the computer offers, or its questions are a touch away. Anything else, a terminal
/// program's prompt or a password among them, has no named choices and is opened to answer.
private struct NeedsCard: View {
    let session: Session
    let open: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button(action: open) {
                HStack {
                    Text("\(Phone.title(of: session)) needs you").font(.headline)
                    Spacer()
                    Image(systemName: "chevron.right").font(.caption)
                }
                .contentShape(Rectangle())
            }.buttonStyle(.borderless)
            if let asking = session.asking {
                AskingView(session: session, asked: asking, open: open).id(asking.token)
            } else {
                Text(session.question ?? session.doing).lineLimit(3)
                    .font(.subheadline).foregroundStyle(.secondary)
            }
        }.padding(12)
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
    @Environment(\.skin) private var skin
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
        if running?.activity == .needsYou { return skin.needsYou }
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
            if !note.preview.isEmpty { return note.preview }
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
