import CoreGraphics
import PhoneLink
import Testing

@testable import PhoneScreens

/// A chart stands over the same cells here as in its workbook, whatever their sizes here.
struct ChartGridTests {
    let grid = ChartGrid(widths: [100, 80, 120], rowHeight: 44)

    @Test func aChartBetweenTwoCornersCoversTheCellsBetweenThem() {
        let frame = grid.frame(
            of: .cells(
                from: ChartCorner(column: 1, row: 2, across: 0.5, down: 0),
                to: ChartCorner(column: 2, row: 5, across: 1, down: 0.5)))
        // B is 100 to 180 across, half of it in; row 3 starts 88 down. C ends at 300; row 6 is
        // half in at 242.
        #expect(frame == CGRect(x: 140, y: 88, width: 160, height: 154))
    }

    @Test func aChartPastTheLastColumnOrAtASizeOfItsOwnStandsAsTheComputerSays() {
        let past = grid.frame(
            of: .sized(
                from: ChartCorner(column: 4, row: 0, across: 0, down: 0), width: 300, height: 200))
        #expect(past == CGRect(x: 300 + ColumnWidths.least, y: 0, width: 300, height: 200))
        #expect(
            grid.frame(of: .fixed(x: 10, y: 20, width: 30, height: 40))
                == CGRect(x: 10, y: 20, width: 30, height: 40))
    }
}
