import PhoneLink
import SwiftUI

/// One session. What was said in it shows as a conversation when the computer can read its
/// agent's history; its terminal shows otherwise, and is a button away either way.
struct SessionScreen: View {
    let session: String
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    /// What this visit shows, once that is known or the person has chosen.
    @State private var showing: Showing?
    /// Whether this visit has asked the computer for the history: what an earlier visit was
    /// told may no longer hold.
    @State private var asked = false

    private enum Showing { case conversation, terminal }

    var body: some View {
        Group {
            switch showing {
            case .conversation where read || runningBridge:
                ConversationScreen(session: session) { showing = .terminal }
            case .none:
                // Until the computer says whether there is a history to read.
                Reaching()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    #if os(iOS)
                        .toolbar(.hidden, for: .tabBar)
                    #endif
            default:
                TerminalScreen(session: session, conversation: read || runningBridge ? { showing = .conversation } : nil)
            }
        }
        .task(id: phone.state) {
            await phone.openHistory(of: session)
            asked = true
        }
        .onChange(of: found, initial: true) { _, found in
            if showing == nil { showing = found }
        }
        .onChange(of: running) { _, running in if !running { dismiss() } }
    }

    /// Whether parts of the session's history are here.
    private var read: Bool { phone.conversations[session]?.parts.isEmpty == false }

    private var runningBridge: Bool { phone.sessions.first { $0.id == session }?.bridge != nil }

    private var running: Bool { phone.sessions.contains { $0.id == session } }

    /// What to show, as far as is known: the conversation once it has come, the terminal once
    /// the computer says there is none or can't say.
    private var found: Showing? {
        if read || runningBridge { return .conversation }
        guard phone.state == .connected, asked else { return nil }
        return !phone.readsHistory || phone.unread.contains(session) ? .terminal : nil
    }
}

/// What was said in a session, as messages are shown: what the person asked on the right, what
/// the agent answered on the left as a page in a bubble, and what it did between folded to a
/// line. Over the bottom of it floats a field that types into the session itself.
struct ConversationScreen: View {
    let session: String
    /// Shows the session's terminal in this screen's place.
    let terminal: () -> Void
    @Environment(Phone.self) private var phone
    @State private var draft = Draft()
    @FocusState private var writing: Bool
    /// The first part here when earlier ones were asked for, to stay on as they come.
    @State private var held: Int?

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    if said.from > 0 {
                        Button("Earlier") {
                            held = said.from
                            Task { await phone.readEarlier(of: session) }
                        }
                        .font(.footnote)
                        .frame(maxWidth: .infinity)
                    }
                    ForEach(Array(said.parts.enumerated()), id: \.offset) { offset, part in
                        PartView(part: part, session: session).id(said.from + offset)
                    }
                    if activity == .working { Working(doing: running?.doing ?? "") }
                }
                .padding(.horizontal, 14).padding(.vertical, 10)
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: said.from) { _, _ in
                if let held { reader.scrollTo(held, anchor: .top) }
                held = nil
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                if activity == .needsYou { asked }
                if requiresUpdate {
                    Text("Update Northroom on your computer to reply safely.")
                        .font(.footnote).foregroundStyle(.secondary).padding()
                } else {
                    let bridge = running?.bridge
                    MessageComposer(draft: draft, focused: $writing,
                        attach: bridge != nil && phone.can.contains("upload")) { text, files in
                        try await send(text, files, expecting: bridge)
                    }
                    .disabled(activity == .needsYou || bridge == "")
                }
            }
        }
        .navigationTitle(running?.agent.isEmpty == false ? running?.agent ?? "" : running?.name ?? "")
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.hidden, for: .tabBar)
        #endif
        .toolbar {
            Menu {
                Button("Terminal", systemImage: "terminal", action: terminal)
            } label: { Label("Session options", systemImage: "ellipsis.circle") }
        }
        // Read again as the session works, and once more as it comes to rest.
        .task(id: activity) {
            await phone.readHistory(of: session)
            while !Task.isCancelled, activity == .working || activity == .needsYou {
                try? await Task.sleep(for: .seconds(2))
                await phone.readHistory(of: session)
            }
        }
    }

    private var said: Conversation {
        phone.conversations[session] ?? Conversation(conversation: "", from: 0, total: 0, parts: [])
    }

    private var running: Session? { phone.sessions.first { $0.id == session } }

    private var activity: Activity? { running?.activity }

    @ViewBuilder private var asked: some View {
        if let running, let review = running.review {
            Permission(session: running, review: review).id(review.token).padding(.horizontal)
        } else if running?.bridge != nil {
            Label("Answer this question on your computer.", systemImage: "desktopcomputer")
                .font(.subheadline).padding()
        } else {
            Button("Open terminal to answer", action: terminal).buttonStyle(.bordered)
        }
    }

    // Older hosts can interpret the Return after typed text as an approval.
    private var requiresUpdate: Bool {
        running?.agent.isEmpty == false && !phone.can.contains("decide")
    }

    private func send(_ text: String, _ files: [String], expecting bridge: String?) async throws {
        guard let running, running.bridge == bridge, running.activity != .needsYou, !requiresUpdate
        else { throw DraftError.changed }
        if let bridge {
            try await phone.deliver(text, files: files, to: session, expecting: bridge)
        } else {
            guard files.isEmpty else { throw DraftError.changed }
            phone.say(text, in: session)
        }
    }
}

/// One part of a conversation.
struct PartView: View {
    let part: Part
    var session: String? = nil

    var body: some View {
        switch part.part {
        case "you": Bubble(text: part.text ?? "", mine: true)
        case "said":
            VStack(alignment: .leading, spacing: 10) {
                ForEach(Array(PageBlock.blocks(of: part.text ?? "").enumerated()), id: \.offset) {
                    _, block in block.view
                }
            }
            .textSelection(.enabled)
            .padding(.horizontal, 16).padding(.vertical, 14)
            .background(.bubble, in: .bubble)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.trailing, 24)
            ReplyFiles(text: part.text ?? "", session: session)
        case "did":
            Steps(steps: part.steps ?? []).padding(.horizontal, 8)
            let written = (part.steps ?? []).filter { step in
                ["edit ", "write ", "create ", "wrote ", "updated "].contains { step.lowercased().hasPrefix($0) }
            }
            if !written.isEmpty { ReplyFiles(text: written.joined(separator: "\n"), session: session) }
        default: EmptyView()
        }
    }
}

/// What the agent did between its words: how many steps and the last of them, and with a tap
/// each of them on a line.
private struct Steps: View {
    let steps: [String]
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button { open.toggle() } label: {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: open ? "chevron.down" : "chevron.right").imageScale(.small)
                    Text(summary).lineLimit(1)
                }
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("Steps")
            if open {
                ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
                    Text(step).padding(.leading, 18)
                }
            }
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var summary: String {
        let last = steps.last ?? ""
        return steps.count == 1 ? last : "\(steps.count) steps · \(last)"
    }
}

/// Shown under the last part while the agent works: what it says it is doing.
private struct Working: View {
    let doing: String

    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(doing.isEmpty ? "Working" : doing).lineLimit(1)
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 8)
        .accessibilityIdentifier("Working")
    }
}
