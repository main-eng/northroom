import SwiftUI

/// The license of every package and work the app is built from, shown as the file the app
/// carries says it (`Acknowledgments.txt`, copied in at build from
/// `apps/native/acknowledgements/phone.txt`, which `tools/acknowledgements` writes).
struct Acknowledgments: View {
    private let pieces = Acknowledgments.pieces(of: Acknowledgments.carried())

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(pieces.indices, id: \.self) { index in
                    Text(pieces[index])
                        .font(.system(.caption, design: .monospaced))
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .textSelection(.enabled)
            .padding()
        }
        .onGround()
        .navigationTitle("Acknowledgments")
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
        #endif
    }

    /// Lines laid out together: the file is thousands of lines, and only the pieces on screen
    /// are laid out.
    static let linesInPiece = 60

    /// The text the app carries, or what to say in a build that carries none.
    static func carried(in bundle: Bundle = .main) -> String {
        guard let file = bundle.url(forResource: "Acknowledgments", withExtension: "txt"),
            let text = try? String(contentsOf: file, encoding: .utf8)
        else { return "This build carries no acknowledgments." }
        return text
    }

    /// `text` in pieces of `linesInPiece` lines, every line kept as it is.
    static func pieces(of text: String, lines: Int = linesInPiece) -> [String] {
        let all = text.split(separator: "\n", omittingEmptySubsequences: false)
        return stride(from: 0, to: all.count, by: lines).map { start in
            all[start..<min(start + lines, all.count)].joined(separator: "\n")
        }
    }
}
