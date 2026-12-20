import Foundation

/// Where a chart stands over a sheet's cells, as the sheet's drawing anchors it (docs/
/// phone-link.md, Charts): between two cells' corners, from a corner at a size of its own, or at
/// points from the top-left of the sheet's first cell. A corner is a cell's column and row, and
/// how far into the cell across and down as shares of it.
public enum ChartPlace: Decodable, Equatable, Sendable {
    case cells(from: ChartCorner, to: ChartCorner)
    case sized(from: ChartCorner, width: Double, height: Double)
    case fixed(x: Double, y: Double, width: Double, height: Double)

    private enum CodingKeys: String, CodingKey { case from, to, size, at }

    public init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        let size = try fields.decodeIfPresent([Double].self, forKey: .size)
        if let from = try fields.decodeIfPresent(ChartCorner.self, forKey: .from) {
            if let to = try fields.decodeIfPresent(ChartCorner.self, forKey: .to) {
                self = .cells(from: from, to: to)
                return
            }
            guard let size, size.count == 2 else { throw ChartPlace.unknown(decoder) }
            self = .sized(from: from, width: size[0], height: size[1])
            return
        }
        guard let at = try fields.decodeIfPresent([Double].self, forKey: .at), at.count == 2,
            let size, size.count == 2
        else { throw ChartPlace.unknown(decoder) }
        self = .fixed(x: at[0], y: at[1], width: size[0], height: size[1])
    }

    private static func unknown(_ decoder: Decoder) -> DecodingError {
        .dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "no chart place"))
    }
}

/// A corner of a cell: its column and row, and how far into it across and down, as shares.
public struct ChartCorner: Decodable, Equatable, Sendable {
    public var column: Int
    public var row: Int
    public var across: Double
    public var down: Double

    public init(column: Int, row: Int, across: Double, down: Double) {
        self.column = column
        self.row = row
        self.across = across
        self.down = down
    }

    public init(from decoder: Decoder) throws {
        var numbers = try decoder.unkeyedContainer()
        column = Int(try numbers.decode(Double.self))
        row = Int(try numbers.decode(Double.self))
        across = try numbers.decode(Double.self)
        down = try numbers.decode(Double.self)
    }
}

/// One thing a chart draws, in points from its top-left: `fill` (a box), `dot` (a circle in a
/// box), `stroke` (a line through points), `shape` (a filled shape through points) or `words`.
/// It is in one of this device's own colours (`ink`: `ground`, `rule`, `text`, `muted`), or in
/// a data colour for each look.
public struct ChartMark: Decodable, Equatable, Sendable {
    public var mark: String
    public var frame: [Double]?
    /// Two numbers a point, across then down.
    public var points: [Double]?
    public var width: Double?
    public var text: String?
    public var x: Double?
    public var top: Double?
    public var height: Double?
    public var size: Double?
    public var weight: Double?
    public var ink: String?
    public var light: String?
    public var dark: String?

    public init(
        mark: String, frame: [Double]? = nil, points: [Double]? = nil, width: Double? = nil,
        text: String? = nil, ink: String? = nil, light: String? = nil, dark: String? = nil
    ) {
        self.mark = mark
        self.frame = frame
        self.points = points
        self.width = width
        self.text = text
        self.ink = ink
        self.light = light
        self.dark = dark
    }
}
