import PhoneLink
import Testing

@testable import PhoneScreens

/// How wide a sheet's columns are set on a phone.
@MainActor
struct ColumnWidthsTests {
    let head = SheetHead(name: "Tasks", columns: ["id", "Title", "A long column name here"], widths: [], rows: 2)

    @Test func eachColumnIsAsWideAsItsNameOrWidestValueWithinALeastAndAMost() {
        let rows: [[TableCell?]] = [
            [TableCell(text: "1"), TableCell(text: "Milk"), nil],
            [
                TableCell(text: "2"),
                TableCell(text: String(repeating: "Eggs, bread and a long note ", count: 8)), nil,
            ],
        ]
        let widths = ColumnWidths.of(head, rows: rows, screen: 390)
        // A one-digit column is as narrow as a column can be.
        #expect(widths[0] == ColumnWidths.least)
        // A long note is held to the most a column takes of the screen, and wraps.
        #expect(widths[1] == (390 * ColumnWidths.mostShare).rounded(.up))
        // An empty column is as wide as its name.
        let name = ColumnWidths.textWidth("A long column name here", in: ColumnWidths.Faces().name)
        #expect(widths[2] == (name + ColumnWidths.inset * 2).rounded(.up))
    }

    @Test func aColumnOfSingleWordsTakesLessOfTheScreenSoTheColumnsBesideItShow() {
        let ids: [[TableCell?]] = [
            [TableCell(text: "40af95d21ccea5efe01f6f60e307227e"), TableCell(text: "Milk"), nil],
            [TableCell(text: "4acf6e42c5fd27df759849be32dbcb29"), TableCell(text: "Eggs"), nil],
        ]
        let widths = ColumnWidths.of(head, rows: ids, screen: 390)
        #expect(widths[0] == (390 * ColumnWidths.wordShare).rounded(.up))
        #expect(ColumnWidths.isOneWord("2026-12-18"))
        #expect(!ColumnWidths.isOneWord("buy milk"))
    }

    @Test func aWideScreenStillHoldsAColumnToTheMost() {
        let rows: [[TableCell?]] = [[nil, TableCell(text: String(repeating: "word ", count: 200)), nil]]
        #expect(ColumnWidths.of(head, rows: rows, screen: 1200)[1] == ColumnWidths.most)
    }

    @Test func theWidestLineOfAValueOnSeveralLinesIsWhatCounts() {
        let face = ColumnWidths.Faces().cell
        let one = ColumnWidths.textWidth("a fairly long line", in: face)
        let several = ColumnWidths.textWidth("short\na fairly long line\nmid", in: face)
        #expect(one == several)
    }

    /// Rows come a window at a time, and the grid looks at them all each time one does: a row
    /// already measured is not measured again unless it says something else. Before, every row
    /// was measured again at each window, with its faces made again for every cell.
    @Test func aRowIsMeasuredOnceAndAgainOnlyWhenItChanges() {
        let measure = ColumnWidths.Measure(head, screen: 390)
        let row = { (title: String) -> [TableCell?] in [TableCell(text: "1"), TableCell(text: title), nil] }
        var rows: [Int: [TableCell?]] = [0: row("Milk"), 1: row("Eggs")]
        measure.take(rows)
        #expect(measure.rowsMeasured == 2)
        measure.take(rows)
        #expect(measure.rowsMeasured == 2, "nothing new")
        rows[2] = row("Bread")
        rows[3] = row("Tea")
        measure.take(rows)
        #expect(measure.rowsMeasured == 4, "only the two that came")
        let narrow = measure.widths[1]
        // A cell typed over to say more is measured again, and its column widens.
        rows[1] = row("Eggs, bread and a long note about the shop on the corner")
        measure.take(rows)
        #expect(measure.rowsMeasured == 5)
        #expect(measure.widths[1] > narrow)
        // A width only grows: the row saying less again keeps the column as wide.
        let wide = measure.widths[1]
        rows[1] = row("Eggs")
        measure.take(rows)
        #expect(measure.widths[1] == wide)
    }

    /// The widths a sheet gets a window of rows at a time are the widths it would get with every
    /// row at once, whatever the order the windows come in.
    @Test func widthsMeasuredAWindowAtATimeAreTheWidthsOfAllRowsAtOnce() {
        let rows: [[TableCell?]] = [
            [TableCell(text: "40af95d21ccea5efe01f6f60e307227e"), TableCell(text: "Milk"), nil],
            [TableCell(text: "2"), TableCell(text: "a note of several words that runs on"), nil],
            [nil, TableCell(text: "Weekday", bold: true), TableCell(text: "$18", align: "end")],
        ]
        let whole = ColumnWidths.of(head, rows: rows, screen: 390)
        let measure = ColumnWidths.Measure(head, screen: 390)
        measure.take([2: rows[2]])
        measure.take([2: rows[2], 0: rows[0]])
        measure.take([2: rows[2], 0: rows[0], 1: rows[1]])
        #expect(measure.widths == whole)
    }
}
