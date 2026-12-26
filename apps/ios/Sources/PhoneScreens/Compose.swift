import PhoneLink
import SwiftUI

/// An agent a conversation can be with, by the command that starts it.
struct Provider: Identifiable {
    let id: String
    let title: String

    static let all = [
        Provider(id: "claude", title: "Claude Code"), Provider(id: "codex", title: "Codex"),
        Provider(id: "agy", title: "Antigravity"), Provider(id: "opencode", title: "OpenCode"),
        Provider(id: "gemini", title: "Gemini"), Provider(id: "grok", title: "Grok"),
        Provider(id: "agent", title: "Cursor"),
    ]

    /// Those to choose from now: `chosen` too, when it is a command of the person's own from an
    /// earlier version.
    static func offered(with chosen: String) -> [Provider] {
        all.contains { $0.id == chosen } || chosen.isEmpty ? all : all + [Provider(id: chosen, title: chosen)]
    }

    static func supportsConversation(_ program: String) -> Bool {
        program != "agent" && all.contains { $0.id == program }
    }
}

/// Starts a conversation: the message, over it who it is for and where they work. The sheet is as
/// tall as that, and a pull down puts it away.
struct Compose: View {
    var about: Item? = nil
    /// Called with the session it started, once the message is in it.
    let opened: (String) -> Void
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var draft = Draft()
    @State private var program = ""
    @State private var folder: Item?
    /// The session, when it runs and the message has yet to reach it.
    @State private var started: String?
    @State private var height: CGFloat = 130
    @FocusState private var writing: Bool

    private var bridged: Bool {
        phone.can.contains("compose") && Provider.supportsConversation(program)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                Picker("Agent", selection: $program) {
                    ForEach(Provider.offered(with: program)) { Text($0.title).tag($0.id) }
                }
                Picker("Folder", selection: $folder) {
                    Text("Whole drive").tag(Item?.none)
                    ForEach(folders) { Text($0.name).tag(Item?.some($0)) }
                }
            }
            .pickerStyle(.menu)
            .tint(.secondary)
            .padding(.horizontal, 12)
            .disabled(draft.busy || started != nil)
            MessageComposer(
                draft: draft, focused: $writing, attach: phone.can.contains("upload"), send: send)
        }
        .padding(.top, 14)
        .fixedSize(horizontal: false, vertical: true)
        .background {
            GeometryReader { room in
                Color.clear.onChange(of: room.size.height, initial: true) { _, tall in height = tall }
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .presentationDetents([.height(height)])
        .presentationDragIndicator(.hidden)
        .modifier(SheetGround())
        .interactiveDismissDisabled(draft.busy)
        .task {
            guard program.isEmpty else { return }
            program = phone.agent
            draft.text = phone.unsaid
            if let about { draft.add(about) }
            writing = true
            await phone.list(folder: nil)
        }
        .onDisappear { phone.unsaid = draft.text }
    }

    private var folders: [Item] {
        if case .listed(_, let items) = phone.folders[Phone.top] { return items.filter(\.isFolder) }
        return []
    }

    private func send(_ text: String, _ files: [String]) async throws {
        if bridged {
            let session: String
            if let started {
                session = started
            } else {
                session = try await phone.begin(program, in: folder)
                started = session
            }
            try await phone.deliver(text, files: files, to: session)
            phone.agent = program
            opened(session)
        } else {
            let message = try await phone.withReferences(text, files: files)
            await phone.ask(message, in: folder, using: program)
            phone.agent = program
            dismiss()
        }
    }
}
