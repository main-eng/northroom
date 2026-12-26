import PhoneLink
import SwiftUI

#if canImport(UIKit)
    import UIKit
#else
    import AppKit
#endif

/// A file's sheets: one grid at a time, and the sheets' names to choose from when there are
/// several.
struct TableView: View {
    let file: String
    let sheets: [SheetHead]
    @State private var shown = 0
    @Environment(Phone.self) private var phone

    var body: some View {
        VStack(spacing: 0) {
            if sheets.indices.contains(shown) {
                SheetGrid(file: file, sheet: shown, head: sheets[shown]).id(shown)
            } else {
                ContentUnavailableView("Nothing here", systemImage: "tablecells")
            }
            if sheets.count > 1 {
                Divider()
                Picker("Sheet", selection: $shown) {
                    ForEach(Array(sheets.enumerated()), id: \.offset) { index, sheet in
                        Text(sheet.name).tag(index)
                    }
                }
                .pickerStyle(.menu)
                .padding(.vertical, 4)
            }
        }
        .onAppear {
            if let index = phone.readingPlaces["sheet-" + file], sheets.indices.contains(index) { shown = index }
        }
        .onChange(of: shown) { _, index in phone.readingPlaces["sheet-" + file] = index }
    }
}

/// One sheet: its column names over its rows, set to be read on a phone. Each column is as wide
/// as its name and the values that have come need, within a least and a most, so short values
/// sit close together and a long one wraps onto a second line instead of being cut. The text is
/// the phone's own reading size. A touch on a row opens it whole (`RowCard`). Rows are asked for
/// a window at a time as they come on screen.
private struct SheetGrid: View {
    let file: String
    let sheet: Int
    let head: SheetHead
    @Environment(Phone.self) private var phone
    /// Each column's width, which only grows as more rows come, so nothing moves under a finger.
    @State private var widths: [Double] = []
    /// What the widths were measured from, so a row that came before is not measured again.
    @State private var measure: ColumnWidths.Measure?
    /// The row open whole, if one is.
    @State private var opened: Int?
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.floatingButtons) private var buttons

    /// The lines a cell of several words wraps onto before it is cut. A cell of one word, an id
    /// or a number, keeps to one line and is cut in its middle.
    private static let lines = 2
    /// The least height of a row: a finger's.
    private static let rowHeight = 44.0
    /// The room over and under a cell's text.
    private static let rowInset = 11.0

    var body: some View {
        let rows = phone.rows[Phone.SheetKey(file: file, sheet: sheet)] ?? [:]
        let over = buttons?.room ?? 0
        let shown = buttons?.shown == true
        GeometryReader { space in
            let top = space.frame(in: .global).minY
            ScrollView([.horizontal, .vertical]) {
                LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                    Section {
                        if charted {
                            withCharts(rows)
                        } else {
                            ForEach(0..<head.rows, id: \.self) { row in
                                line(rows[row] ?? [], row: row)
                                    .task { phone.askRows(around: row, sheet: sheet, of: file) }
                            }
                        }
                    } header: {
                        line(head.columns.map { TableCell(text: $0, bold: true) }, row: nil)
                            // The names stand under the buttons that float, on a ground that reaches
                            // up behind those, and right under the clock when they are away.
                            .padding(.top, over).onBar().padding(.top, -over)
                            .visualEffect { names, place in
                                let least = shown ? top + over : top
                                return names.offset(y: max(0, least - place.frame(in: .global).minY))
                            }
                    }
                }
                .scrollTargetLayout()
                .padding(.top, over)
                // A short sheet starts at the top left, not in the middle.
                .frame(
                    minWidth: space.size.width, minHeight: space.size.height, alignment: .topLeading)
            }
            .modifier(ReadingPlace(key: "rows-\(sheet)-\(file)"))
            .onAppear { fit(rows, within: space.size.width) }
            // A row that came, or a cell typed over to say more.
            .onChange(of: rows) { fit(rows, within: space.size.width) }
            // Another reading size measures every column anew.
            .onChange(of: typeSize) {
                widths = []
                measure = nil
                fit(rows, within: space.size.width)
            }
        }
        .modifier(UnderButtons())
        .sheet(isPresented: Binding(get: { opened != nil }, set: { if !$0 { opened = nil } })) {
            RowCard(file: file, sheet: sheet, head: head, row: $opened).givesWay().environment(phone)
        }
    }

    /// Whether the sheet's charts are drawn over its cells: it has some, and the computer lays
    /// them out for this device.
    private var charted: Bool { !(head.charts ?? []).isEmpty && phone.drawsCharts }

    /// A row's height on a sheet with charts: every row one line, so a chart stands over the
    /// same cells as in its workbook.
    private var chartRowHeight: Double {
        let line = ColumnWidths.lineHeight(PlatformFont.preferredFont(forTextStyle: .subheadline))
        return max(SheetGrid.rowHeight, (line + 2 * SheetGrid.rowInset).rounded(.up))
    }

    /// The rows with the sheet's charts over them, where its drawing places them; the grid
    /// reaches as far as they do.
    private func withCharts(_ rows: [Int: [TableCell?]]) -> some View {
        let grid = ChartGrid(
            widths: head.columns.indices.map {
                widths.indices.contains($0) ? widths[$0] : ColumnWidths.least
            },
            rowHeight: chartRowHeight)
        return ZStack(alignment: .topLeading) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(0..<head.rows, id: \.self) { row in
                    line(rows[row] ?? [], row: row)
                        .task { phone.askRows(around: row, sheet: sheet, of: file) }
                }
            }
            ForEach(Array((head.charts ?? []).enumerated()), id: \.offset) { index, place in
                let frame = grid.frame(of: place)
                ChartView(
                    key: Phone.ChartKey(file: file, sheet: sheet, chart: index), size: frame.size
                )
                .frame(width: frame.width, height: frame.height)
                .padding(.leading, frame.minX)
                .padding(.top, frame.minY)
                .accessibilityIdentifier("chart \(index)")
            }
        }
    }

    /// Widens each column to what its name and the rows of `rows` not measured yet need,
    /// within `within` the screen's width.
    private func fit(_ rows: [Int: [TableCell?]], within: Double) {
        let measured: ColumnWidths.Measure
        if let measure, measure.screen == within {
            measured = measure
        } else {
            measured = ColumnWidths.Measure(head, screen: within)
            measure = measured
        }
        measured.take(rows)
        let fitted = measured.widths.enumerated().map { column, width in
            max(width, widths.indices.contains(column) ? widths[column] : 0)
        }
        if fitted != widths { widths = fitted }
    }

    /// One row: a cell a column. A touch on a cell of row `row` opens the row whole; the column
    /// names (`nil`) open nothing.
    private func line(_ cells: [TableCell?], row: Int?) -> some View {
        HStack(alignment: .top, spacing: 0) {
            ForEach(Array(head.columns.indices), id: \.self) { column in
                let cell = cells.indices.contains(column) ? cells[column] : nil
                let at = row.map { CellAt(sheet: sheet, row: $0, column: column) }
                let oneWord = ColumnWidths.isOneWord(cell?.text ?? "")
                Text(cell?.text ?? "")
                    .font(row == nil ? ColumnWidths.nameFont : ColumnWidths.cellFont)
                    .fontWeight(row == nil || cell?.bold == true ? .semibold : .regular)
                    .foregroundStyle(row == nil ? .secondary : .primary)
                    .lineLimit(oneWord || (charted && row != nil) ? 1 : SheetGrid.lines)
                    .truncationMode(oneWord ? .middle : .tail)
                    .multilineTextAlignment(textAlignment(of: cell))
                    .padding(.horizontal, ColumnWidths.inset)
                    .padding(.vertical, SheetGrid.rowInset)
                    .frame(
                        width: widths.indices.contains(column) ? widths[column] : ColumnWidths.least,
                        alignment: alignment(of: cell)
                    )
                    .frame(
                        minHeight: charted && row != nil ? chartRowHeight : SheetGrid.rowHeight,
                        maxHeight: charted && row != nil ? chartRowHeight : nil, alignment: .top)
                    .overlay {
                        if let at, isTyped(at) {
                            Rectangle().strokeBorder(Color.accentColor, lineWidth: 2)
                        }
                    }
                    .contentShape(Rectangle())
                    .onTapGesture {
                        if let row { opened = row }
                    }
                    .accessibilityIdentifier(at.map { "cell \($0.row) \($0.column)" } ?? "column")
            }
        }
        .overlay(alignment: .bottom) { Divider() }
    }

    /// Whether the cell `at` is the one being typed over.
    private func isTyped(_ at: CellAt) -> Bool {
        phone.typing?.file == file && phone.typing?.target == .cell(at)
    }

    private func alignment(of cell: TableCell?) -> Alignment {
        switch cell?.align {
        case "center": .top
        case "end": .topTrailing
        default: .topLeading
        }
    }

    private func textAlignment(of cell: TableCell?) -> TextAlignment {
        switch cell?.align {
        case "center": .center
        case "end": .trailing
        default: .leading
        }
    }
}

/// One row of a sheet, whole: each field a line, its column's name over all it says, as a
/// record opens in a database app. A touch on a field types it over, and the arrows step to the
/// rows before and after.
private struct RowCard: View {
    let file: String
    let sheet: Int
    let head: SheetHead
    @Binding var row: Int?
    @Environment(Phone.self) private var phone

    var body: some View {
        NavigationStack {
            if let shown = row {
                let cells = phone.rows[Phone.SheetKey(file: file, sheet: sheet)]?[shown] ?? []
                List {
                    ForEach(Array(head.columns.enumerated()), id: \.offset) { column, name in
                        field(name, cells.indices.contains(column) ? cells[column]?.text ?? "" : "") {
                            phone.type(over: .cell(CellAt(sheet: sheet, row: shown, column: column)), in: file)
                            row = nil
                        }
                        .accessibilityIdentifier("field \(column)")
                    }
                    .skinnedRows()
                }
                .listStyle(.plain)
                .onGround()
                .navigationTitle("Row \(shown + 1)")
                #if os(iOS)
                    .navigationBarTitleDisplayMode(.inline)
                #endif
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Done") { row = nil }
                    }
                    ToolbarItemGroup(placement: .primaryAction) {
                        Button {
                            row = shown - 1
                        } label: {
                            Image(systemName: "chevron.up")
                        }
                        .disabled(shown == 0)
                        .accessibilityLabel("Previous row")
                        Button {
                            row = shown + 1
                        } label: {
                            Image(systemName: "chevron.down")
                        }
                        .disabled(shown + 1 >= head.rows)
                        .accessibilityLabel("Next row")
                    }
                }
                .task(id: shown) { phone.askRows(around: shown, sheet: sheet, of: file) }
            }
        }
        .presentationDetents([.medium, .large])
    }

    /// One field: its column's name over what it says, all of it.
    private func field(_ name: String, _ text: String, typeOver: @escaping () -> Void) -> some View {
        Button(action: typeOver) {
            VStack(alignment: .leading, spacing: 4) {
                Text(name).font(.footnote).foregroundStyle(.secondary)
                Text(text.isEmpty ? "Empty" : text)
                    .font(.body)
                    .foregroundStyle(text.isEmpty ? .tertiary : .primary)
                    .multilineTextAlignment(.leading)
            }
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// How wide each column of a sheet is set on a phone, from the text it holds.
enum ColumnWidths {
    /// The type of a cell and of a column's name: the phone's own reading sizes.
    static let cellFont = Font.subheadline
    static let nameFont = Font.footnote
    /// The room on each side of a cell's text.
    static let inset = 12.0
    /// The least width of a column: room for a short number or a tick.
    static let least = 64.0
    /// The most width of a column, and the most share of the screen it takes.
    static let most = 320.0
    static let mostShare = 0.7
    /// The most share of the screen a single word takes: an id or a code, which is cut in its
    /// middle, so the columns beside it show.
    static let wordShare = 0.45

    /// The height of a line of text in `font`.
    static func lineHeight(_ font: PlatformFont) -> Double {
        #if canImport(UIKit)
            font.lineHeight
        #else
            font.ascender - font.descender + font.leading
        #endif
    }

    /// The faces text is measured in, at the reading size of when they were made.
    struct Faces {
        let cell: PlatformFont
        let boldCell: PlatformFont
        let name: PlatformFont

        init() {
            let cellSize = PlatformFont.preferredFont(forTextStyle: .subheadline).pointSize
            let nameSize = PlatformFont.preferredFont(forTextStyle: .footnote).pointSize
            cell = PlatformFont.systemFont(ofSize: cellSize, weight: .regular)
            boldCell = PlatformFont.systemFont(ofSize: cellSize, weight: .semibold)
            name = PlatformFont.systemFont(ofSize: nameSize, weight: .semibold)
        }
    }

    /// A sheet's columns' widths as its rows come, for a screen `screen` points wide: each row is
    /// measured once, and again only when it says something else, in faces made once. A width
    /// only grows. A class, so what it has measured is kept as it is, not copied, as rows come.
    @MainActor
    final class Measure {
        let screen: Double
        private let faces: Faces
        /// Each column's width: what its name or its widest value measured so far needs.
        private(set) var widths: [Double]
        /// The rows measured, as they were then.
        private var measured: [Int: [TableCell?]] = [:]
        /// How many rows have been measured, a row measured again counted again.
        private(set) var rowsMeasured = 0

        init(_ head: SheetHead, screen: Double) {
            let faces = Faces()
            self.screen = screen
            self.faces = faces
            widths = head.columns.map { name in
                ColumnWidths.width(
                    ColumnWidths.textWidth(name, in: faces.name), oneWord: false, screen: screen)
            }
        }

        /// Widens each column to what the rows of `rows` not measured yet, or since changed, need.
        func take(_ rows: [Int: [TableCell?]]) {
            for (row, cells) in rows where measured[row] != cells {
                measured[row] = cells
                rowsMeasured += 1
                for (column, cell) in cells.enumerated() where widths.indices.contains(column) {
                    guard let cell else { continue }
                    widths[column] = max(widths[column], width(of: cell))
                }
            }
        }

        private func width(of cell: TableCell) -> Double {
            let face = cell.bold == true ? faces.boldCell : faces.cell
            return ColumnWidths.width(
                ColumnWidths.textWidth(cell.text, in: face), oneWord: ColumnWidths.isOneWord(cell.text),
                screen: screen)
        }
    }

    /// Each column's width for `rows` all at once (`Measure`).
    @MainActor
    static func of(_ head: SheetHead, rows: [[TableCell?]], screen: Double) -> [Double] {
        let measure = Measure(head, screen: screen)
        measure.take(Dictionary(uniqueKeysWithValues: rows.enumerated().map { ($0.offset, $0.element) }))
        return measure.widths
    }

    /// The width a column needs for text `textWidth` wide on a screen `screen` points wide: with
    /// room on each side, and no less than `least` nor more than `most` or `mostShare` of the
    /// screen (`wordShare` for a single word, which is cut in its middle).
    static func width(_ textWidth: Double, oneWord: Bool, screen: Double) -> Double {
        let widest = min(most, max(least, screen * mostShare))
        let shown = oneWord ? min(textWidth, screen * wordShare - inset * 2) : textWidth
        return min(widest, max(least, (shown + inset * 2).rounded(.up)))
    }

    /// Whether `text` is one word: no space or line in it.
    static func isOneWord(_ text: String) -> Bool {
        !text.contains(where: \.isWhitespace)
    }

    /// The width `text` is set in `face`, its longest line where it has several.
    static func textWidth(_ text: String, in face: PlatformFont) -> Double {
        text.split(separator: "\n", omittingEmptySubsequences: false).map {
            Double((String($0) as NSString).size(withAttributes: [.font: face]).width)
        }.max() ?? 0
    }
}

#if canImport(UIKit)
    typealias PlatformFont = UIFont
#else
    typealias PlatformFont = NSFont
#endif
