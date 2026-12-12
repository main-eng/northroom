import PhoneLink
import SwiftUI

/// A chat with the person's agent, as messages are shown: what they asked on the right, what it
/// answered on the left, and a field to ask the next thing.
struct ChatScreen: View {
    let chat: UUID
    @Environment(Phone.self) private var phone
    @State private var draft = Draft()
    @FocusState private var writing: Bool

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 10) {
                if let about = talk?.about {
                    Label(about, systemImage: "doc.text")
                        .font(.footnote).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                }
                ForEach(Array((talk?.turns ?? []).enumerated()), id: \.offset) { _, turn in
                    Bubble(text: turn.asked, mine: true)
                    if let answer = turn.answer {
                        PartView(part: Part(part: "said", text: answer))
                    } else {
                        Thinking()
                    }
                }
            }
            .padding(.horizontal, 14).padding(.vertical, 10)
        }
        .defaultScrollAnchor(.bottom)
        .scrollDismissesKeyboard(.interactively)
        .overlay { if talk?.turns.isEmpty ?? true { empty } }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            MessageComposer(draft: draft, focused: $writing, attach: phone.can.contains("upload"), send: send)
                .disabled(phone.starting || (talk?.waiting ?? false))
        }
        .navigationTitle(Provider.name(talk?.turns.last?.agent ?? phone.agent))
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.hidden, for: .tabBar)
        #endif
        .onAppear {
            phone.readChat(chat)
            if talk?.turns.isEmpty ?? true { writing = true }
        }
        .onChange(of: talk?.turns) { _, _ in phone.readChat(chat) }
    }

    private var talk: Chat? { phone.chats.first { $0.id == chat } }

    private var empty: some View {
        ContentUnavailableView {
            Label("Ask anything", systemImage: "bubble.left.and.text.bubble.right")
        } description: {
            Text("Your agent on \(phone.computer?.name ?? "your computer") answers, with your files to hand.")
        }
    }

    private func send(_ text: String, _ files: [String]) async throws {
        let prompt = try await phone.withReferences(text, files: files)
        await phone.chat(prompt, in: chat, using: talk?.turns.last?.agent)
    }
}

/// One message. An answer's bold, slanted and code words are shown as such.
struct Bubble: View {
    let text: String
    let mine: Bool

    var body: some View {
        Text(shown)
            .textSelection(.enabled)
            .padding(.horizontal, 16).padding(.vertical, 11)
            .foregroundStyle(mine ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .background(
                mine ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(Color.bubble),
                in: .bubble
            )
            .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
            .padding(mine ? .leading : .trailing, 44)
    }

    private var shown: AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard !mine, let marked = try? AttributedString(markdown: text, options: options) else {
            return AttributedString(text)
        }
        return marked
    }
}

/// Shown where the answer will be while the agent works on it.
private struct Thinking: View {
    var body: some View {
        HStack(spacing: 8) {
            ProgressView()
            Text("Thinking").foregroundStyle(.secondary)
        }
        .font(.subheadline)
        .padding(.horizontal, 16).padding(.vertical, 11)
        .background(.bubble, in: .bubble)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityIdentifier("Thinking")
    }
}

extension Shape where Self == RoundedRectangle {
    /// The shape of a message.
    static var bubble: RoundedRectangle { RoundedRectangle(cornerRadius: 22, style: .continuous) }
}

extension ShapeStyle where Self == Color {
    /// What a message that is not the person's is filled with: a step off the background.
    static var bubble: Color {
        #if os(iOS)
            Color(uiColor: .secondarySystemBackground)
        #else
            Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

extension View {
    /// Glass in a shape where the system has it, and its material where it does not.
    @ViewBuilder func glass(in shape: some Shape) -> some View {
        if #available(iOS 26.0, macOS 26.0, *) {
            glassEffect(.regular, in: shape)
        } else {
            background(.regularMaterial, in: shape)
        }
    }
}

/// A file opened from the inbox: the file, and a field that starts a chat about it.
struct ReportScreen: View {
    let report: Report
    /// Called with the chat a question started.
    let asked: (UUID) -> Void
    @Environment(Phone.self) private var phone
    @State private var draft = Draft()
    @FocusState private var writing: Bool

    var body: some View {
        FileScreen(item: report.item)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                MessageComposer(draft: draft, focused: $writing, attach: phone.can.contains("upload"), prompt: "Ask about this", send: send)
                    .disabled(phone.starting)
            }
    }

    private func send(_ question: String, _ files: [String]) async throws {
        let prompt = try await phone.withReferences(question, files: files)
        let chat = phone.newChat(about: report.path)
        await phone.chat(prompt, in: chat)
        asked(chat)
    }
}

/// A file a row of the inbox tells of, and where it is from the top of the drive.
struct Report: Hashable {
    let item: Item
    let path: String
}
