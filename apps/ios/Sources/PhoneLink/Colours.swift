import Foundation

/// The grounds this device draws code on in its light and dark looks, each `#rrggbb`: the
/// computer moves each colour of code until it reads there at 4.5:1, as it does for its own
/// (docs/phone-link.md, Code in its colours).
public struct Grounds: Equatable, Hashable, Sendable {
    public var light: String
    public var dark: String

    public init(light: String, dark: String) {
        self.light = light
        self.dark = dark
    }

    var fields: [String: String] { ["light": light, "dark": dark] }
}

/// Code in its colours, as the computer colours it, for both of this device's looks.
public struct CodeColours: Decodable, Equatable, Sendable {
    public var light: Inked
    public var dark: Inked

    public init(light: Inked, dark: Inked) {
        self.light = light
        self.dark = dark
    }

    /// The runs of one look.
    public func inked(dark isDark: Bool) -> Inked { isDark ? dark : light }

    /// The whole length the runs cover, in UTF-16 units.
    public var units: Int { light.units }
}

/// Code's runs in one look, end to end over its text: each run's colour is one of `inks`, by
/// its place.
public struct Inked: Decodable, Equatable, Sendable {
    public var inks: [String]
    public var runs: [InkRun]

    public init(inks: [String], runs: [InkRun]) {
        self.inks = inks
        self.runs = runs
    }

    public var units: Int { runs.reduce(0) { $0 + $1.length } }

    /// Each run as a stretch of the text in UTF-16 units, with its colour (`nil` for the text's
    /// own) and style.
    public var spans: [InkSpan] {
        var at = 0
        return runs.map { run in
            defer { at += run.length }
            let ink = inks.indices.contains(run.ink) ? inks[run.ink] : nil
            return InkSpan(from: at, length: run.length, ink: ink, style: run.style)
        }
    }

    /// The runs over `text`, which these runs coloured as `before`: a stretch typed since is in
    /// the text's own colour, and what is either side of it keeps its colours, as the
    /// computer's own view keeps a line's colours where its text did not change until it is
    /// coloured again. Runs that do not cover `before` are no runs of it, and give none.
    public func spans(over text: String, colouredAs before: String) -> [InkSpan] {
        let old = Array(before.utf16)
        guard units == old.count else { return [] }
        let new = Array(text.utf16)
        if old == new { return spans }
        let kept = Inked.unchanged(old, new)
        let removed = old.count - kept.start - kept.end
        let added = new.count - kept.start - kept.end
        var shifted: [InkSpan] = []
        for span in spans {
            let end = span.from + span.length
            // The part before the change.
            let head = min(end, kept.start) - span.from
            if head > 0 { shifted.append(span.with(from: span.from, length: head)) }
            // The part after it, moved by what the change added.
            let tailFrom = max(span.from, old.count - kept.end)
            if end > tailFrom {
                shifted.append(span.with(from: tailFrom - removed + added, length: end - tailFrom))
            }
        }
        if added > 0 {
            shifted.append(InkSpan(from: kept.start, length: added, ink: nil, style: 0))
        }
        // A run the change cut in two, with nothing typed between, is one again.
        return shifted.sorted { $0.from < $1.from }.reduce(into: []) { joined, span in
            if let last = joined.last, last.from + last.length == span.from,
                (last.ink, last.style) == (span.ink, span.style)
            {
                joined[joined.count - 1].length += span.length
            } else {
                joined.append(span)
            }
        }
    }

    /// How many units `old` and `new` begin and end with alike, the end never reaching into the
    /// beginning.
    static func unchanged(_ old: [UInt16], _ new: [UInt16]) -> (start: Int, end: Int) {
        let most = min(old.count, new.count)
        var start = 0
        while start < most, old[start] == new[start] { start += 1 }
        var end = 0
        while end < most - start, old[old.count - 1 - end] == new[new.count - 1 - end] { end += 1 }
        return (start, end)
    }
}

/// One run, sent as `[length, ink]` or `[length, ink, style]`: its length in UTF-16 units, its
/// colour by its place in `inks`, and bold (1), underlined (2) or struck through (4), added
/// together.
public struct InkRun: Decodable, Equatable, Sendable {
    public var length: Int
    public var ink: Int
    public var style: Int

    public init(length: Int, ink: Int, style: Int = 0) {
        self.length = length
        self.ink = ink
        self.style = style
    }

    public init(from decoder: Decoder) throws {
        var numbers = try decoder.unkeyedContainer()
        length = try numbers.decode(Int.self)
        ink = try numbers.decode(Int.self)
        style = numbers.isAtEnd ? 0 : try numbers.decode(Int.self)
    }
}

/// A stretch of code in one colour and style, in UTF-16 units from the text's start.
public struct InkSpan: Equatable, Sendable {
    public var from: Int
    public var length: Int
    /// `#rrggbb`, or `nil` for the text's own colour.
    public var ink: String?
    public var style: Int

    public init(from: Int, length: Int, ink: String?, style: Int) {
        self.from = from
        self.length = length
        self.ink = ink
        self.style = style
    }

    public var bold: Bool { style & 1 != 0 }
    public var underlined: Bool { style & 2 != 0 }
    public var struck: Bool { style & 4 != 0 }

    func with(from: Int, length: Int) -> InkSpan {
        InkSpan(from: from, length: length, ink: ink, style: style)
    }
}

/// A code block of what an agent said, in its colours: its source, by which this device finds
/// it among the blocks it reads, and the colours.
public struct SaidCode: Decodable, Equatable, Sendable {
    public var text: String
    public var colours: CodeColours

    public init(text: String, colours: CodeColours) {
        self.text = text
        self.colours = colours
    }

    private enum CodingKeys: String, CodingKey { case text }

    public init(from decoder: Decoder) throws {
        text = try decoder.container(keyedBy: CodingKeys.self).decode(String.self, forKey: .text)
        colours = try CodeColours(from: decoder)
    }
}

/// A source file's text in its colours (`colours`), as it was `units` UTF-16 units long when the
/// computer read it.
struct ColoursWire: Decodable {
    var file: String
    var units: Int
    var light: Inked
    var dark: Inked
}
