import PhoneLink
import SwiftUI

/// A chat with the person's agent, as messages are shown: what they asked on the right, what it
/// answered on the left, and a field to ask the next thing.
struct ChatScreen: View {
    let chat: UUID
    @Environment(Phone.self) private var phone
    @State private var message = ""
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
                        Bubble(text: answer, mine: false)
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
            MessageField(prompt: "Message", text: $message, focused: $writing, send: send)
                .disabled(talk?.waiting ?? false)
        }
        .navigationTitle(talk?.turns.isEmpty ?? true ? "New Chat" : "Chat")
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

    private func send() {
        let asked = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !asked.isEmpty else { return }
        message = ""
        Task { await phone.chat(asked, in: chat) }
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

/// A line to write, in one pill of glass that floats over what is above it. The button that
/// sends it is inside the pill, and there only once something is written.
struct MessageField: View {
    let prompt: String
    @Binding var text: String
    var focused: FocusState<Bool>.Binding
    let send: () -> Void

    var body: some View {
        HStack(alignment: .bottom, spacing: 6) {
            TextField(prompt, text: $text, axis: .vertical)
                .lineLimit(1...5)
                .focused(focused)
                .padding(.vertical, 14)
                .accessibilityIdentifier(prompt)
            if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Button(action: send) {
                    Image(systemName: "arrow.up.circle.fill").font(.system(size: 34))
                }
                .padding(.bottom, 7)
                .accessibilityLabel("Send")
            }
        }
        .padding(.leading, 20).padding(.trailing, 8)
        .glass(in: RoundedRectangle(cornerRadius: 25, style: .continuous))
        .padding(.horizontal, 12).padding(.vertical, 8)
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
    @State private var message = ""
    @FocusState private var writing: Bool

    var body: some View {
        FileScreen(item: report.item)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                MessageField(prompt: "Ask about this", text: $message, focused: $writing, send: send)
            }
    }

    private func send() {
        let question = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !question.isEmpty else { return }
        message = ""
        let chat = phone.newChat(about: report.path)
        Task { await phone.chat(question, in: chat) }
        asked(chat)
    }
}

/// A file a row of the inbox tells of, and where it is from the top of the drive.
struct Report: Hashable {
    let item: Item
    let path: String
}
