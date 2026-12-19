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
    /// The row open whole, if one is.
    @State private var opened: Int?
    @Environment(\.dynamicTypeSize) private var typeSize

    /// The lines a cell of several words wraps onto before it is cut. A cell of one word, an id
    /// or a number, keeps to one line and is cut in its middle.
    private static let lines = 2
    /// The least height of a row: a finger's.
    private static let rowHeight = 44.0

    var body: some View {
        let rows = phone.rows[Phone.SheetKey(file: file, sheet: sheet)] ?? [:]
        GeometryReader { space in
            ScrollView([.horizontal, .vertical]) {
                LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                    Section {
                        ForEach(0..<head.rows, id: \.self) { row in
                            line(rows[row] ?? [], row: row)
                                .task { phone.askRows(around: row, sheet: sheet, of: file) }
                        }
                    } header: {
                        line(head.columns.map { TableCell(text: $0, bold: true) }, row: nil)
                            .background(.bar)
                    }
                }
                .scrollTargetLayout()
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
                fit(rows, within: space.size.width)
            }
        }
        .sheet(isPresented: Binding(get: { opened != nil }, set: { if !$0 { opened = nil } })) {
            RowCard(file: file, sheet: sheet, head: head, row: $opened).environment(phone)
        }
    }

    /// Widens each column to what its name and `rows` need, within `within` the screen's width.
    private func fit(_ rows: [Int: [TableCell?]], within: Double) {
        let fitted = ColumnWidths.of(head, rows: Array(rows.values), screen: within)
        widths = fitted.enumerated().map { column, width in
            max(width, widths.indices.contains(column) ? widths[column] : 0)
        }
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
                    .lineLimit(oneWord ? 1 : SheetGrid.lines)
                    .truncationMode(oneWord ? .middle : .tail)
                    .multilineTextAlignment(textAlignment(of: cell))
                    .padding(.horizontal, ColumnWidths.inset)
                    .padding(.vertical, 11)
                    .frame(
                        width: widths.indices.contains(column) ? widths[column] : ColumnWidths.least,
                        alignment: alignment(of: cell)
                    )
                    .frame(minHeight: SheetGrid.rowHeight, alignment: .top)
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
                }
                .listStyle(.plain)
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
    /// The most share of the screen a column of single words takes: ids and codes, which are
    /// cut in their middle, so the columns beside them show.
    static let wordShare = 0.45

    /// Each column's width: its name or its widest value of `rows`, whichever is wider, with room
    /// on each side, and no less than `least` nor more than `most` or `mostShare` of `screen`
    /// (`wordShare` for the values of a column of single words).
    static func of(_ head: SheetHead, rows: [[TableCell?]], screen: Double) -> [Double] {
        let widest = min(most, max(least, screen * mostShare))
        return head.columns.indices.map { column in
            let name = textWidth(head.columns[column], bold: true, name: true)
            let cells = rows.compactMap { row -> TableCell? in
                row.indices.contains(column) ? row[column] : nil
            }
            let longest = cells.map { textWidth($0.text, bold: $0.bold == true, name: false) }.max() ?? 0
            let words = !cells.isEmpty && cells.allSatisfy { isOneWord($0.text) }
            let shown = words ? min(longest, screen * wordShare - inset * 2) : longest
            let needed = max(name, shown) + inset * 2
            return min(widest, max(least, needed.rounded(.up)))
        }
    }

    /// Whether `text` is one word: no space or line in it.
    static func isOneWord(_ text: String) -> Bool {
        !text.contains(where: \.isWhitespace)
    }

    /// The width `text` is set in, its longest line where it has several.
    static func textWidth(_ text: String, bold: Bool, name: Bool) -> Double {
        let style: PlatformFont.TextStyle = name ? .footnote : .subheadline
        let size = PlatformFont.preferredFont(forTextStyle: style).pointSize
        let font = PlatformFont.systemFont(ofSize: size, weight: bold ? .semibold : .regular)
        return text.split(separator: "\n", omittingEmptySubsequences: false).map {
            Double((String($0) as NSString).size(withAttributes: [.font: font]).width)
        }.max() ?? 0
    }
}

#if canImport(UIKit)
    typealias PlatformFont = UIFont
#else
    typealias PlatformFont = NSFont
#endif
