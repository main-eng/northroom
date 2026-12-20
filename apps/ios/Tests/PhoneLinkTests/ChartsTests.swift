import Foundation
import Testing

@testable import PhoneLink

/// A workbook's charts, as the computer places and lays them out (docs/phone-link.md, Charts).
struct ChartsTests {
    @Test func aSheetSaysWhereItsChartsStandOverItsCells() throws {
        let message = Data(
            ##"{"type":"table","file":"w1","sheets":[{"name":"Sales","columns":["A","B"],"widths":[64,64],"rows":20,"charts":[{"from":[1,2,0.5,0],"to":[8,17,1,0.5]},{"from":[0,0,0,0],"size":[300,200]},{"at":[10,20],"size":[300,200]}]},{"name":"Plain","columns":["A"],"widths":[64],"rows":1}]}"##
                .utf8)
        guard case .table(_, let sheets) = try #require(Tell(message)) else {
            Issue.record("not a table")
            return
        }
        #expect(
            sheets[0].charts == [
                .cells(
                    from: ChartCorner(column: 1, row: 2, across: 0.5, down: 0),
                    to: ChartCorner(column: 8, row: 17, across: 1, down: 0.5)),
                .sized(
                    from: ChartCorner(column: 0, row: 0, across: 0, down: 0), width: 300,
                    height: 200),
                .fixed(x: 10, y: 20, width: 300, height: 200),
            ])
        #expect(sheets[1].charts == nil)
    }

    @Test func aChartIsAskedForAtTheSizeItStandsAtAndComesAsMarks() throws {
        let ask = Ask.chart(
            file: "w1", sheet: 0, chart: 1, width: 480.4, height: 299.6,
            grounds: Grounds(light: "#ffffff", dark: "#000000"))
        #expect(
            String(decoding: ask.encoded(), as: UTF8.self)
                == ##"{"chart":1,"file":"w1","grounds":{"dark":"#000000","light":"#ffffff"},"height":300,"sheet":0,"type":"chart","width":480}"##
        )
        let message = Data(
            ##"{"type":"chart","file":"w1","sheet":0,"chart":1,"width":480.0,"height":300.0,"marks":[{"mark":"fill","frame":[0,0,480,300],"ink":"ground"},{"mark":"stroke","points":[0,0,10,5],"width":2.0,"light":"#257de0","dark":"#338ced"},{"mark":"words","text":"Sales","x":10,"top":12,"height":20,"size":14,"weight":600,"ink":"text"}]}"##
                .utf8)
        guard
            case .chart(let file, let sheet, let chart, let width, _, let marks) = try #require(
                Tell(message))
        else {
            Issue.record("not a chart")
            return
        }
        #expect((file, sheet, chart, width) == ("w1", 0, 1, 480))
        #expect(marks.map(\.mark) == ["fill", "stroke", "words"])
        #expect(marks[1].dark == "#338ced")
        #expect(marks[2].text == "Sales")
        #expect(
            Tell(Data(##"{"type":"no-chart","file":"w1","sheet":0,"chart":4}"##.utf8))
                == .noChart(file: "w1", sheet: 0, chart: 4))
    }

    @Test func aModelSaysItsStillOrThatItIsBeingDrawn() {
        #expect(
            String(decoding: Ask.model(file: "m1").encoded(), as: UTF8.self)
                == ##"{"file":"m1","type":"model"}"##)
        #expect(
            Tell(Data(##"{"type":"model","file":"m1","still":"iVBORw=="}"##.utf8))
                == .model(file: "m1", still: Data(base64Encoded: "iVBORw=="), drawing: false))
        #expect(
            Tell(Data(##"{"type":"model","file":"m1","drawing":true}"##.utf8))
                == .model(file: "m1", still: nil, drawing: true))
        #expect(Tell(Data(##"{"type":"no-model","file":"m1"}"##.utf8)) == .noModel(file: "m1"))
    }
}
