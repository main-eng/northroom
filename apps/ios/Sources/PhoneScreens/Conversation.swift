import PhoneLink
import SwiftUI

/// One session. What was said in it shows as a conversation when the computer can read its
/// agent's history; its terminal shows otherwise, and where the agent asks what only the terminal
/// can answer.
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
                    .onGround()
                    .headless()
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
        // It may have ended before the computer was reached, too.
        .onChange(of: ended) { _, ended in if ended { dismiss() } }
        // What it comes to while it is on screen is not news in the inbox.
        .onChange(of: phone.notes.last { $0.session == session }, initial: true) { _, note in
            if let note { phone.read(note.id) }
        }
    }

    /// Whether parts of the session's history are here.
    private var read: Bool { phone.conversations[session]?.parts.isEmpty == false }

    private var runningBridge: Bool { phone.sessions.first { $0.id == session }?.bridge != nil }

    private var ended: Bool { phone.toldSessions && !phone.sessions.contains { $0.id == session } }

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
                // Not a lazy stack: scrolled to where a part is about to leave, that one laid itself out
                // without end, as Home's did, and the app stood still. Earlier parts come as asked for.
                VStack(alignment: .leading, spacing: 14) {
                    if said.from > 0 {
                        Button("Earlier") {
                            held = said.from
                            Task { await phone.readEarlier(of: session) }
                        }
                        .font(.footnote)
                        .foregroundStyle(.tint)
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
                } else if let call = phone.call, call.session == session {
                    CallBar(call: call)
                } else {
                    let bridge = running?.bridge
                    MessageComposer(
                        draft: draft, focused: $writing,
                        attach: bridge != nil && phone.can.contains("upload"),
                        stop: activity == .working ? { phone.stop(session) } : nil,
                        talk: phone.offersCall(in: session) ? { startCall() } : nil
                    ) { text, files in
                        try await send(text, files, expecting: bridge)
                    }
                    .disabled(activity == .needsYou || bridge == "")
                }
            }
        }
        .onGround()
        .headless()
        .navigationTitle(running.map(Phone.title) ?? "")
        #if os(iOS)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if let running { Titled(session: running) }
                }
            }
        #endif
        // Read as it comes on screen, and once more as the session comes to rest. A computer that
        // does not say what is new by itself is asked while the session works.
        .task(id: activity) {
            await phone.hear(session)
            while !Task.isCancelled, !phone.tellsOfTheSaid, activity == .working || activity == .needsYou {
                try? await Task.sleep(for: .seconds(2))
                await phone.readHistory(of: session)
            }
        }
        .onDisappear { phone.leaveHearing(session) }
        .onChange(of: phone.callFailed, initial: true) { _, failed in
            guard let failed, failed.session == session else { return }
            draft.error = failed.why
            phone.callFailed = nil
        }
    }

    private func startCall() {
        writing = false
        draft.error = nil
        phone.startCall(in: session)
    }

    private var said: Conversation {
        phone.conversations[session] ?? Conversation(conversation: "", from: 0, total: 0, parts: [])
    }

    private var running: Session? { phone.sessions.first { $0.id == session } }

    private var activity: Activity? { running?.activity }

    @ViewBuilder private var asked: some View {
        if let running, let asking = running.asking {
            AskingView(session: running, asked: asking).id(asking.token).padding(.horizontal)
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

/// What a conversation is for and the folder it is in, beside the way back.
private struct Titled: View {
    let session: Session

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(Phone.title(of: session)).font(.subheadline.weight(.semibold))
            if let place = Phone.place(of: session) {
                Text(place).font(.caption).foregroundStyle(.secondary)
            }
        }
        .lineLimit(1)
        .frame(maxWidth: 236, alignment: .leading)
        .fixedSize()
        .padding(.horizontal, 6)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// One part of a conversation.
struct PartView: View {
    let part: Part
    var session: String? = nil

    var body: some View {
        switch part.part {
        case "you": AskedView(part: part)
        case "said":
            Said(text: part.text ?? "", code: part.code ?? [])
            ReplyFiles(text: part.text ?? "", session: session)
        case "did":
            Steps(steps: part.steps ?? []).padding(.horizontal, 8)
            let written = (part.steps ?? []).filter { step in
                ["edit ", "write ", "create ", "wrote ", "updated "].contains { step.lowercased().hasPrefix($0) }
            }
            if !written.isEmpty { ReplyFiles(text: written.joined(separator: "\n"), session: session) }
        case "agents": Agents(agents: part.agents ?? []).padding(.horizontal, 8)
        default: EmptyView()
        }
    }
}

/// The agents the agent started together, as the computer shows them where they were started
/// (ADR-0026): a line that says they were started, or that they ran and for how long, over a line
/// each that says how it stands or how it ended. Nothing of them opens: what they found is the
/// agent's to say.
private struct Agents: View {
    let agents: [Sub]
    @Environment(\.skin) private var skin

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(summary).foregroundStyle(.secondary)
            ForEach(agents, id: \.id) { agent in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    sign(agent.state)
                    Text(titled(agent)).lineLimit(1)
                    Text(doing(agent))
                        .foregroundStyle(agent.state == "needs-you" ? skin.needsYou : .secondary)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
            }
        }
        .font(.footnote)
        .padding(.horizontal, 12).padding(.vertical, 10)
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(.quaternary))
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityIdentifier("Agents")
    }

    /// That they were started, while any of them works or waits on the person; else that they
    /// ran, and for how long when the computer knows.
    private var summary: String {
        let many = agents.count == 1 ? "1 agent" : "\(agents.count) agents"
        if agents.contains(where: { $0.state == "working" || $0.state == "needs-you" }) {
            return "Started \(many)"
        }
        let began = agents.map(\.began)
        let ended = agents.map(\.ended)
        guard !began.contains(nil), !ended.contains(nil),
            let first = began.compactMap({ $0 }).min(), let last = ended.compactMap({ $0 }).max()
        else { return "Ran \(many)" }
        return "Ran \(many) · \(took(last - first))"
    }

    private func doing(_ agent: Sub) -> String {
        let steps = agent.steps == 1 ? "1 step" : "\(agent.steps) steps"
        let files = agent.files == 0 ? nil : agent.files == 1 ? "1 file changed" : "\(agent.files) files changed"
        let time = agent.began.flatMap { began in agent.ended.map { took($0 - began) } }
        let done = { (lead: String?) in ([lead, steps, files, time].compactMap { $0 }).joined(separator: " · ") }
        switch agent.state {
        case "working": return agent.last.isEmpty ? "Working" : agent.last
        case "needs-you": return "Needs you"
        case "stopped": return done("Stopped")
        case "failed": return done("Failed")
        default: return done(nil)
        }
    }

    /// How long `millis` milliseconds are: in seconds under a minute, in minutes under an hour,
    /// else in hours and minutes, as the computer says it.
    private func took(_ millis: Int) -> String {
        let seconds = millis / 1000
        switch seconds {
        case ..<60: return "\(max(seconds, 1)) s"
        case ..<3600: return "\(seconds / 60) min"
        default: return "\(seconds / 3600) h \(seconds % 3600 / 60) min"
        }
    }

    @ViewBuilder private func sign(_ state: String) -> some View {
        switch state {
        case "working": ProgressView().controlSize(.mini)
        case "needs-you":
            Image(systemName: "exclamationmark.circle.fill").foregroundStyle(skin.needsYou)
        case "finished": Image(systemName: "checkmark.circle.fill").foregroundStyle(skin.finished)
        case "failed": Image(systemName: "xmark.circle.fill").foregroundStyle(.red)
        case "stopped": Image(systemName: "stop.circle").foregroundStyle(.secondary)
        default: Image(systemName: "circle").foregroundStyle(.secondary)
        }
    }
}

/// What an agent is called on its row: its title, else what kind of agent it is.
private func titled(_ agent: Sub) -> String {
    [agent.title, agent.about].first { !$0.isEmpty } ?? "Agent"
}

/// What an agent said: its Markdown as a page in a bubble on the left, its code blocks in the
/// colours the computer sent with it.
private struct Said: View {
    let text: String
    let code: [SaidCode]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(PageBlock.blocks(of: text).enumerated()), id: \.offset) {
                _, block in block.view
            }
        }
        .environment(\.codeGround, .saidCode)
        .environment(
            \.saidCode,
            Dictionary(code.map { ($0.text, $0.colours) }, uniquingKeysWith: { first, _ in first })
        )
        .textSelection(.enabled)
        .padding(.horizontal, 16).padding(.vertical, 14)
        .background(.bubble, in: .bubble)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.trailing, 24)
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
