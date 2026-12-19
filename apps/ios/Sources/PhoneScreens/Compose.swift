import PhoneLink
import SwiftUI

struct Provider: Identifiable {
    let id: String
    let title: String

    static let all = [
        Provider(id: "claude", title: "Claude Code"), Provider(id: "codex", title: "Codex"),
        Provider(id: "agy", title: "Antigravity"), Provider(id: "opencode", title: "OpenCode"),
        Provider(id: "gemini", title: "Gemini"), Provider(id: "grok", title: "Grok"),
        Provider(id: "agent", title: "Cursor"),
    ]

    static func name(_ program: String) -> String {
        all.first { $0.id == program }?.title ?? "Custom command"
    }

    static func supportsConversation(_ program: String) -> Bool {
        program != "agent" && all.contains { $0.id == program }
    }
}

struct ProviderPicker: View {
    @Binding var program: String
    var body: some View {
        Picker("Agent", selection: $program) {
            ForEach(Provider.all) { provider in Text(provider.title).tag(provider.id) }
            if !Provider.all.contains(where: { $0.id == program }) {
                Text("Custom command").tag(program)
            }
        }
        .pickerStyle(.menu)
    }
}

struct PhoneSettings: View {
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var clearing = false
    @State private var forgetting = false
    @State private var custom = ""

    var body: some View {
        @Bindable var phone = phone
        NavigationStack {
            Form {
                Section("Default agent") {
                    ProviderPicker(program: $phone.agent)
                    DisclosureGroup("Custom command") {
                        TextField("Command", text: $custom)
                            .autocorrectionDisabled()
                            #if os(iOS)
                                .textInputAutocapitalization(.never)
                            #endif
                        Button("Use command") { phone.agent = command }
                            .disabled(command.isEmpty || command.contains(where: \.isNewline))
                    }
                }
                Section {
                    Button("Clear Inbox", role: .destructive) { clearing = true }
                        .confirmationDialog("Clear notes and completed chats from this phone?", isPresented: $clearing) {
                            Button("Clear Inbox", role: .destructive) { phone.clearNotes() }
                        } message: { Text("Your files and running sessions will stay on the computer.") }
                    Button("Forget This Computer", role: .destructive) { forgetting = true }
                        .confirmationDialog("Disconnect and remove this computer from the phone?", isPresented: $forgetting) {
                            Button("Forget This Computer", role: .destructive) {
                                dismiss()
                                Task { await phone.forget() }
                            }
                        }
                } header: { Text(phone.computer?.name ?? "Computer") }
                Section {
                    NavigationLink("Acknowledgments") { Acknowledgments() }
                }
            }
            .navigationTitle("Settings")
            .toolbar { Button("Done") { dismiss() } }
            .onAppear { if Provider.name(phone.agent) == "Custom command" { custom = phone.agent } }
        }
    }

    private var command: String { custom.trimmingCharacters(in: .whitespacesAndNewlines) }
}

enum Destination {
    case session(String)
    case chat(UUID)
}

/// One place to choose a program, a folder and the kind of conversation.
struct Compose: View {
    var about: Item? = nil
    let opened: (Destination) -> Void
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    @State private var draft = Draft()
    @State private var program = ""
    @State private var quick = false
    @State private var folder: Item?
    @State private var started: String?
    @FocusState private var writing: Bool

    private var bridged: Bool {
        phone.can.contains("compose") && Provider.supportsConversation(program)
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Form {
                    Section {
                        ProviderPicker(program: $program)
                        Picker("Start", selection: $quick) {
                            Text("Live session").tag(false)
                            Text("Quick chat").tag(true)
                        }
                        if !quick {
                            Picker("In", selection: $folder) {
                                Text("Whole drive").tag(Item?.none)
                                ForEach(spaces) { space in Text(space.name).tag(Item?.some(space)) }
                            }
                        }
                    } footer: {
                        if quick {
                            Text("Answers are saved in Chats. Some agents receive recent messages from this chat with each follow-up.")
                        } else if !bridged {
                            Text("This command runs in a terminal on your computer.")
                        } else {
                            Text("Continue this conversation on either device.")
                        }
                    }
                }.disabled(draft.busy || started != nil)
                MessageComposer(draft: draft, focused: $writing, attach: phone.can.contains("upload"), send: send)
            }
            .navigationTitle("New conversation")
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.disabled(draft.busy)
                }
            }
            .interactiveDismissDisabled(draft.busy)
            .task {
                guard program.isEmpty else { return }
                program = phone.agent
                if let about { draft.add(about) }
                writing = true
                await phone.list(folder: nil)
            }
        }
    }

    private var spaces: [Item] {
        if case .listed(_, let items) = phone.folders[Phone.top] { return items.filter(\.isFolder) }
        return []
    }

    private func send(_ text: String, _ files: [String]) async throws {
        if quick {
            let message = try await phone.withReferences(text, files: files)
            let id = phone.newChat()
            await phone.chat(message, in: id, using: program)
            opened(.chat(id))
        } else if bridged {
            let id: String
            if let started { id = started }
            else {
                id = try await phone.begin(program, in: folder)
                started = id
            }
            try await phone.deliver(text, files: files, to: id)
            opened(.session(id))
        } else {
            let message = try await phone.withReferences(text, files: files)
            await phone.ask(message, in: folder, using: program)
            dismiss()
        }
    }
}
