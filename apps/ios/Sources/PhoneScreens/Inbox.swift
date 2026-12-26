import PhoneLink
import SwiftUI

/// The inbox: the sessions that need an answer, then those at work, then the rest, newest first. A
/// row not yet opened has a dot and a heavier name. The pencil starts a conversation.
struct InboxScreen: View {
    @Environment(Phone.self) private var phone
    /// The session on screen, when one is.
    @State private var path = NavigationPath()
    @State private var composing = false
    /// Clearing a row never stops its session. It is back on new activity, or when the list is
    /// pulled down.
    @State private var cleared = Set<String>()

    var body: some View {
        NavigationStack(path: $path) {
            List {
                Group {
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
                    ForEach(notes) { note in
                        Button { open(note) } label: { InboxRow(note: note, running: running(note)) }
                            .buttonStyle(.plain)
                            .edgeToEdge()
                            .swipeActions {
                                Button("Clear", systemImage: "trash", role: .destructive) { clear(note) }
                            }
                    }
                    ForEach(remaining) { session in
                        Button { path.append(session.id) } label: {
                            SessionRow(session: session).padding(.horizontal, 16).padding(.vertical, 10)
                                .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain).edgeToEdge()
                        .swipeActions {
                            Button("Clear", systemImage: "trash", role: .destructive) {
                                cleared.insert(session.id)
                            }
                        }
                    }
                }
                .skinnedRows()
            }
            .listStyle(.plain)
            .onGround()
            .overlay {
                if needing.isEmpty && working.isEmpty && remaining.isEmpty && notes.isEmpty { empty }
            }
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
            .toolbar {
                ToolbarItem(placement: .principal) { Text("").accessibilityHidden(true) }
                ToolbarItem(placement: .primaryAction) {
                    Button("Compose", systemImage: "square.and.pencil") { composing = true }
                }
            }
            .sheet(isPresented: $composing) {
                Compose { session in
                    composing = false
                    path.append(session)
                }
                .givesWay()
            }
            .onChange(of: phone.sessions) { _, sessions in
                guard !cleared.isEmpty else { return }
                let quiet = sessions.filter { $0.activity == .idle || $0.activity == .finished }
                cleared.formIntersection(quiet.map(\.id))
            }
            .refreshable { cleared.removeAll() }
        }
    }

    @ViewBuilder private var empty: some View {
        if phone.state == .connected {
            ContentUnavailableView("No sessions", systemImage: "tray")
        } else {
            Reaching()
        }
    }

    private var needing: [Session] { phone.sessions.filter { $0.activity == .needsYou } }
    private var working: [Session] { phone.sessions.filter { $0.activity == .working } }

    /// The notes, newest first. A session listed above has no second row here.
    private var notes: [Note] {
        let above = Set((needing + working).map(\.id))
        return phone.notes.filter { !above.contains($0.session) }.sorted { $0.at > $1.at }
    }

    /// The sessions at rest that no note tells of.
    private var remaining: [Session] {
        let listed = cleared.union(phone.notes.map(\.session))
        return phone.sessions.filter {
            ($0.activity == .idle || $0.activity == .finished) && !listed.contains($0.id)
        }
    }

    /// The session a row is for, while it runs.
    private func running(_ note: Note) -> Session? {
        phone.sessions.first { $0.id == note.session }
    }

    private func clear(_ note: Note) {
        if running(note) != nil { cleared.insert(note.session) }
        phone.clear(note.id)
    }

    private func open(_ note: Note) {
        phone.read(note.id)
        if running(note) != nil { path.append(note.session) }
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
                        .lineLimit(2).multilineTextAlignment(.leading)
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
        RowFrame(title: Phone.title(of: session), when: "Working", words: words) {
            ProgressView().controlSize(.mini)
        }
    }

    /// Where it works, or what it says when that is no task.
    private var words: String { Phone.task(of: session) == nil ? session.doing : session.folder }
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

    private var dot: Color {
        if running?.activity == .needsYou { return skin.needsYou }
        return note.read ? .clear : skin.accent ?? .accentColor
    }

    /// Its task as it is now, or as it was when the session ended.
    private var title: String { running.map(Phone.title) ?? note.name }

    /// Where it works and what it said last, or what it came to.
    private var words: String {
        let place = running.flatMap(Phone.place)
        if !note.preview.isEmpty { return [place, note.preview].compactMap { $0 }.joined(separator: " · ") }
        let doing = running.map(\.doing).flatMap { $0.isEmpty ? nil : $0 } ?? note.doing
        let more = doing.isEmpty || doing == title ? nil : doing
        return [state, place, more].compactMap { $0 }.joined(separator: " · ")
    }

    private var state: String {
        guard let running else { return "Ended" }
        switch running.activity {
        case .needsYou: return "Needs you"
        case .finished: return "Finished"
        case .working: return "Working"
        default: return "At its prompt"
        }
    }
}
