import PhoneLink
import SwiftUI

#if canImport(UIKit)
    import UIKit
#endif

/// A workbook's charts, drawn over its cells where its sheet places them, as the computer draws
/// them (ADR-0015): the computer reads each chart and lays it out at the size it stands at here,
/// so its title, legend and labels fit that size; this device draws the marks.
extension Phone {
    /// Whether the computer lays out a workbook's charts for this device; one from before shows
    /// the cells alone.
    public var drawsCharts: Bool { can.contains("charts") }

    /// One chart of a sheet of a file.
    public struct ChartKey: Hashable, Sendable {
        public var file: String
        public var sheet: Int
        public var chart: Int
    }

    /// What a chart draws, laid out at a size.
    public struct ChartDrawing: Equatable, Sendable {
        public var width: Double
        public var height: Double
        public var marks: [ChartMark]
    }

    /// Asks for the chart `key` laid out `width` × `height` points, its data on the screen's
    /// ground.
    public func askChart(_ key: ChartKey, width: Double, height: Double) {
        guard drawsCharts else { return }
        send(
            .chart(
                file: key.file, sheet: key.sheet, chart: key.chart, width: width, height: height,
                grounds: Ground.chart.grounds(in: looks)))
    }

    func tookChart(_ key: ChartKey, _ drawing: ChartDrawing?) {
        charts[key] = drawing
    }
}

/// How a sheet with charts is laid out here, so a chart stands over the same cells as in its
/// workbook: every row one height, each column as wide as the grid made it.
struct ChartGrid {
    let widths: [Double]
    let rowHeight: Double

    /// Where `place` stands, from the top-left of the first row's first cell.
    func frame(of place: ChartPlace) -> CGRect {
        switch place {
        case .cells(let from, let to):
            let (start, end) = (corner(from), corner(to))
            return CGRect(
                x: start.x, y: start.y, width: max(end.x - start.x, 0),
                height: max(end.y - start.y, 0))
        case .sized(let from, let width, let height):
            let start = corner(from)
            return CGRect(x: start.x, y: start.y, width: width, height: height)
        case .fixed(let x, let y, let width, let height):
            return CGRect(x: x, y: y, width: width, height: height)
        }
    }

    /// A corner of a cell: the cell's top-left, and as far into it as the same share of the
    /// cell here as of the workbook's. A column past the last stands where it would at the
    /// least width.
    private func corner(_ corner: ChartCorner) -> CGPoint {
        let column = max(corner.column, 0)
        let left: Double
        let width: Double
        if column < widths.count {
            left = widths.prefix(column).reduce(0, +)
            width = widths[column]
        } else {
            left = widths.reduce(0, +) + Double(column - widths.count) * ColumnWidths.least
            width = ColumnWidths.least
        }
        let row = Double(max(corner.row, 0))
        return CGPoint(
            x: left + min(max(corner.across, 0), 1) * width,
            y: (row + min(max(corner.down, 0), 1)) * rowHeight)
    }
}

/// One chart: what the computer laid out for the size it stands at, asked for again when that
/// size changes, as columns widen while rows come.
struct ChartView: View {
    let key: Phone.ChartKey
    let size: CGSize
    @Environment(Phone.self) private var phone
    @Environment(\.colorScheme) private var scheme
    @Environment(\.skin) private var skin

    /// How long a size must hold before the chart is laid out for it: columns widen in steps
    /// as rows come.
    private static let settle: Duration = .milliseconds(250)

    var body: some View {
        let drawing = phone.charts[key]
        Canvas { context, canvas in
            guard let drawing, drawing.width > 0, drawing.height > 0 else { return }
            // Until the chart comes at a new size, the last one is fitted to it.
            context.scaleBy(
                x: canvas.width / drawing.width, y: canvas.height / drawing.height)
            for mark in drawing.marks { draw(mark, in: &context) }
        }
        .background(Ground.chart)
        .overlay {
            if drawing == nil { ProgressView() }
        }
        .accessibilityElement()
        .accessibilityLabel(title(of: drawing) ?? "Chart")
        .task(id: Size(size)) {
            if drawing != nil { try? await Task.sleep(for: ChartView.settle) }
            guard !Task.isCancelled, size.width > 0, size.height > 0 else { return }
            phone.askChart(key, width: size.width, height: size.height)
        }
    }

    /// A size, rounded to whole points, so a chart is not asked for again for less.
    private struct Size: Equatable {
        let width: Int
        let height: Int

        init(_ size: CGSize) {
            width = Int(size.width.rounded())
            height = Int(size.height.rounded())
        }
    }

    /// The chart's title: its first words, set larger than the rest.
    private func title(of drawing: Phone.ChartDrawing?) -> String? {
        drawing?.marks.filter { $0.mark == "words" }.max { ($0.size ?? 0) < ($1.size ?? 0) }?.text
    }

    private func colour(of mark: ChartMark) -> Color {
        if let data = scheme == .dark ? mark.dark : mark.light, let colour = Color(hex: data) {
            return colour
        }
        switch mark.ink {
        case "ground": return Ground.chart.color(in: skin)
        case "rule": return skin.line ?? Color.primary.opacity(0.1)
        case "muted": return skin.muted ?? .secondary
        default: return skin.text ?? .primary
        }
    }

    private func draw(_ mark: ChartMark, in context: inout GraphicsContext) {
        let colour = colour(of: mark)
        switch mark.mark {
        case "fill":
            guard let frame = CGRect(frame: mark.frame) else { return }
            context.fill(Path(frame), with: .color(colour))
        case "dot":
            guard let frame = CGRect(frame: mark.frame) else { return }
            context.fill(Path(ellipseIn: frame), with: .color(colour))
        case "stroke":
            context.stroke(
                traced(mark.points ?? []), with: .color(colour),
                style: StrokeStyle(lineWidth: mark.width ?? 1, lineCap: .round, lineJoin: .round))
        case "shape":
            var shape = traced(mark.points ?? [])
            shape.closeSubpath()
            context.fill(shape, with: .color(colour))
        case "words": drawWords(mark, colour, in: &context)
        default: break
        }
    }

    /// A path through points given two numbers each.
    private func traced(_ numbers: [Double]) -> Path {
        var path = Path()
        for at in stride(from: 0, to: numbers.count - 1, by: 2) {
            let point = CGPoint(x: numbers[at], y: numbers[at + 1])
            if at == 0 { path.move(to: point) } else { path.addLine(to: point) }
        }
        return path
    }

    /// A line of text on the baseline of text its size centred in its box, in the faces the
    /// computer measured it in.
    private func drawWords(_ mark: ChartMark, _ colour: Color, in context: inout GraphicsContext) {
        guard let text = mark.text, let x = mark.x, let top = mark.top, let height = mark.height,
            let size = mark.size
        else { return }
        let font = Faces.font(size: size, weight: mark.weight ?? 400, mono: false)
        let resolved = context.resolve(Text(text).font(font).foregroundStyle(colour))
        let (ascent, descent) = Faces.rise(size: size, mono: false)
        let baseline = top + (height - (ascent + descent)) / 2 + ascent
        let own = resolved.firstBaseline(in: CGSize(width: 100_000, height: 100_000))
        context.draw(resolved, at: CGPoint(x: x, y: baseline - own), anchor: .topLeading)
    }
}
