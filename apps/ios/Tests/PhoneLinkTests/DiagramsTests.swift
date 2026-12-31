import Foundation
import Testing

@testable import PhoneLink

/// A Mermaid diagram as it is asked for and comes drawn (docs/phone-link.md, Diagrams).
struct DiagramsTests {
    @Test func aDiagramIsAskedForByItsSourceAndComesDrawnInBothLooks() {
        let ask = Ask.diagram(
            token: "d1", source: "flowchart TD\n A --> B", light: Paper(ground: "#ffffff", ink: "#000000"),
            dark: Paper(ground: "#000000", ink: "#ffffff"))
        #expect(
            String(decoding: ask.encoded(), as: UTF8.self)
                == ##"{"dark":{"ground":"#000000","ink":"#ffffff"},"light":{"ground":"#ffffff","ink":"#000000"},"source":"flowchart TD\n A --> B","token":"d1","type":"diagram"}"##
        )
        let drawn = Data(
            #"{"type":"diagram","token":"d1","light":{"svg":"<svg/>","width":80.5,"height":120.0},"dark":{"svg":"<svg />","width":80.5,"height":120.0}}"#
                .utf8)
        #expect(
            Tell(drawn)
                == .diagram(
                    token: "d1",
                    Sketches(
                        light: Sketch(svg: "<svg/>", width: 80.5, height: 120),
                        dark: Sketch(svg: "<svg />", width: 80.5, height: 120))))
        #expect(
            Tell(Data(#"{"type":"no-diagram","token":"d1","why":"Parse error"}"#.utf8))
                == .noDiagram(token: "d1", why: "Parse error"))
    }
}
