import PhoneLink
import SwiftUI

/// Plain filenames, inline code, and local Markdown links. Only the paired
/// computer can confirm a file. Never open a URL supplied by an agent here.
struct ReplyFiles: View {
    let text: String
    var session: String?
    @Environment(Phone.self) private var phone
    @State private var found: [String] = []
    @State private var missing = false
    @State private var preview: Item?

    private static let references = try? NSRegularExpression(
        pattern: #"\[[^\]\n]*\]\(([^)\n]+)\)|`([^`\n]+)`|(?:^|\s)([^\s`<>\[\]()]+)"#)
    static func paths(in text: String) -> [String] {
        guard let references else { return [] }
        let sample = String(text.prefix(32768))
        var paths: [String] = []
        references.enumerateMatches(in: sample, range: NSRange(sample.startIndex..., in: sample)) { match, _, stop in
            guard let match,
                let span = (1...3).compactMap({ Range(match.range(at: $0), in: sample) }).first
            else { return }
            let raw = String(sample[span])
            guard !raw.hasPrefix("..") else { return }
            let word = raw.trimmingCharacters(in: CharacterSet(charactersIn: ".,;:!?\"'*"))
            let path = word.removingPercentEncoding ?? word
            let ext = (path as NSString).pathExtension
            guard !ext.isEmpty, ext.count <= 12, ext.allSatisfy({ $0.isLetter || $0.isNumber }),
                !path.contains(":"), !path.contains("@"), !path.contains("\\"),
                !path.split(separator: "/").contains(".."), path.utf8.count < 1024,
                !paths.contains(path) else { return }
            paths.append(path)
            if paths.count >= 8 { stop.pointee = true }
        }
        return paths
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(found, id: \.self) { path in
                Button {
                    Task {
                        var names = path.split(separator: "/").map(String.init)
                        guard let name = names.popLast() else { return }
                        preview = await phone.file(named: name, in: names)
                        missing = preview == nil
                    }
                } label: {
                    HStack {
                        Image(systemName: "doc.text")
                        Text(path).lineLimit(2).truncationMode(.middle)
                        Spacer()
                        Image(systemName: "chevron.right").font(.caption)
                    }
                    .font(.subheadline).padding(12).background(.bubble, in: RoundedRectangle(cornerRadius: 14))
                }.accessibilityLabel("Open " + path)
            }
        }
        .task(id: text) {
            guard phone.can.contains("resolve") else { return }
            let candidates = Self.paths(in: text)
            if !candidates.isEmpty { try? await Task.sleep(for: .milliseconds(250)) }
            var paths: [String] = []
            for path in candidates {
                guard !Task.isCancelled else { return }
                let token = UUID().uuidString
                if let resolved = await phone.request(.resolve(token: token, session: session, path: path), token: token),
                   !resolved.isEmpty, !paths.contains(resolved) { paths.append(resolved) }
            }
            if !Task.isCancelled { found = paths }
        }
        .sheet(item: $preview) { item in
            NavigationStack {
                FileScreen(item: item).toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Close") { preview = nil } }
                }
            }
            .givesWay()
        }
        .alert("This file is no longer available", isPresented: $missing) {}
    }
}
