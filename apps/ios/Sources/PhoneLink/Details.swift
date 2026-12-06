import Foundation

/// One labelled line of the text a file holds about itself (`Title: Blue Monday`).
public struct Detail: Equatable, Identifiable, Sendable {
    public var id: Int
    public var label: String
    public var value: String

    /// The labelled lines of `text`, top to bottom; `nil` when a line is not a label, a colon
    /// and a value.
    public static func details(of text: String) -> [Detail]? {
        var found: [Detail] = []
        for line in text.components(separatedBy: "\n") {
            let said = line.hasSuffix("\r") ? String(line.dropLast()) : line
            if said.isEmpty { continue }
            guard let colon = said.firstIndex(of: ":") else { return nil }
            let label = String(said[..<colon])
            if label.trimmingCharacters(in: .whitespaces).isEmpty { return nil }
            var value = said[said.index(after: colon)...]
            if value.hasPrefix(" ") { value = value.dropFirst() }
            found.append(Detail(id: found.count, label: label, value: String(value)))
        }
        return found.isEmpty ? nil : found
    }

    /// `text` with each labelled line saying what `details` say, its line breaks as they were.
    public static func text(_ text: String, saying details: [Detail]) -> String {
        var next = 0
        let lines = text.components(separatedBy: "\n").map { line -> String in
            let ending = line.hasSuffix("\r") ? "\r" : ""
            let said = ending.isEmpty ? line : String(line.dropLast())
            guard !said.isEmpty, said.contains(":"), details.indices.contains(next) else {
                return line
            }
            let detail = details[next]
            next += 1
            // A line that says what it said keeps its bytes.
            if Detail.details(of: said)?.first?.value == detail.value { return line }
            return "\(detail.label): \(detail.value)\(ending)"
        }
        return lines.joined(separator: "\n")
    }
}
