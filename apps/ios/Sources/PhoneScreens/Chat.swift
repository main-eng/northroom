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
                .padding(.horizontal, 12).padding(.vertical, 8)
                .background(.bar)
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
private struct Bubble: View {
    let text: String
    let mine: Bool

    var body: some View {
        Text(shown)
            .textSelection(.enabled)
            .padding(.horizontal, 14).padding(.vertical, 9)
            .foregroundStyle(mine ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .background(
                mine ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.quaternary),
                in: RoundedRectangle(cornerRadius: 18, style: .continuous)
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
        .padding(.horizontal, 14).padding(.vertical, 9)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityIdentifier("Thinking")
    }
}

/// A line to write and the button that sends it, as Messages has them.
struct MessageField: View {
    let prompt: String
    @Binding var text: String
    var focused: FocusState<Bool>.Binding
    let send: () -> Void

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            TextField(prompt, text: $text, axis: .vertical)
                .lineLimit(1...5)
                .focused(focused)
                .padding(.horizontal, 14).padding(.vertical, 9)
                .background(.quaternary, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                .accessibilityIdentifier(prompt)
            Button(action: send) {
                Image(systemName: "arrow.up.circle.fill").font(.title)
            }
            .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .accessibilityLabel("Send")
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
                    .padding(.horizontal, 12).padding(.vertical, 8)
                    .background(.bar)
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
