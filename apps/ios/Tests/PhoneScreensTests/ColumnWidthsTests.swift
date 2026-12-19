import PhoneLink
import Testing

@testable import PhoneScreens

/// How wide a sheet's columns are set on a phone.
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
        let name = ColumnWidths.textWidth("A long column name here", bold: true, name: true)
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
        let one = ColumnWidths.textWidth("a fairly long line", bold: false, name: false)
        let several = ColumnWidths.textWidth("short\na fairly long line\nmid", bold: false, name: false)
        #expect(one == several)
    }
}
