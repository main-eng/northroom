import PhoneLink
import SwiftUI

/// The device can deny a request or approve it once. Persistent authorization
/// and questions that require other choices stay on the computer.
struct Permission: View {
    let session: Session
    let review: Review
    @Environment(Phone.self) private var phone
    @State private var inspecting = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(session.agent.isEmpty ? session.name : session.agent, systemImage: "hand.raised")
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            Text(review.title.isEmpty ? "Permission requested" : review.title)
                .font(.headline).lineLimit(3)
            Button("Review request") { inspecting = true }
                .font(.subheadline)
            if let error { Text(error).font(.footnote).foregroundStyle(.red) }
            if review.detail.isEmpty && review.title.count < 70 { actions }
        }
        .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        .background(.bubble, in: .bubble)
        .buttonStyle(.borderless)
        .sheet(isPresented: $inspecting) {
            NavigationStack {
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        Text(session.folder).font(.subheadline).foregroundStyle(.secondary)
                        Text(review.title).font(.headline)
                        if !review.detail.isEmpty {
                            ReviewDetail(text: review.detail)
                        }
                        if !review.allow { Text("To approve this request, use your computer.") }
                        if let error { Text(error).foregroundStyle(.red) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading).padding()
                }
                .navigationTitle("Review request")
                .toolbar { Button("Close") { inspecting = false } }
                .safeAreaInset(edge: .bottom) { actions.padding() }
            }
        }
    }

    private var actions: some View {
        HStack {
            Button(role: .destructive) { decide(false) } label: {
                Text("Reject").frame(maxWidth: .infinity)
            }.buttonStyle(.bordered)
            if review.allow {
                Button { decide(true) } label: {
                    Text("Allow once").frame(maxWidth: .infinity)
                }.buttonStyle(.borderedProminent)
            }
        }
        .controlSize(.large)
        .disabled(busy || phone.state != .connected)
    }

    private func decide(_ allow: Bool) {
        busy = true
        error = nil
        Task {
            if await phone.decide(session.id, review: review, allow: allow) {
                inspecting = false
            } else {
                busy = false
                error = "Couldn’t confirm this request. Check the latest message on your computer."
            }
        }
    }
}

/// Display the bridge's fenced code literally. Preserve every command and
/// every change marker, including lines the Markdown renderer would interpret.
private struct ReviewDetail: View {
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(sections.enumerated()), id: \.offset) { _, section in
                if section.code {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(section.lines.enumerated()), id: \.offset) { _, line in
                            Text(verbatim: line)
                                .foregroundStyle(colour(line, diff: section.diff))
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .font(.system(.callout, design: .monospaced))
                    .padding(12).background(.bubble, in: RoundedRectangle(cornerRadius: 12))
                } else {
                    Text(verbatim: section.lines.joined(separator: "\n")).font(.subheadline.weight(.medium))
                }
            }
        }.textSelection(.enabled)
    }

    private func colour(_ line: String, diff: Bool) -> Color {
        if diff && line.hasPrefix("-") { return .red }
        if diff && line.hasPrefix("+") { return .green }
        return .primary
    }

    private struct Section {
        var lines: [String]
        var code = false
        var diff = false
    }

    private var sections: [Section] {
        var sections = [Section]()
        let lines = text.components(separatedBy: "\n")
        var index = 0
        while index < lines.count {
            let line = lines[index]
            let fence = String(line.prefix(while: { $0 == "`" }))
            index += 1
            if fence.count >= 3, ["", "diff", "json"].contains(String(line.dropFirst(fence.count))),
                let end = lines[index...].firstIndex(of: fence) {
                sections.append(Section(lines: Array(lines[index..<end]), code: true, diff: line.hasSuffix("diff")))
                index = end + 1
            } else if !line.isEmpty {
                let path = fence.count == 1 && line.hasSuffix("`") && line.count > 2
                sections.append(Section(lines: [path ? String(line.dropFirst().dropLast()) : line]))
            }
        }
        return sections
    }
}
