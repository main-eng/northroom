import Foundation
import Testing

@testable import PhoneLink

/// Code in its colours, as the computer sends it (docs/phone-link.md, Code in its colours).
struct ColoursTests {
    let grounds = Grounds(light: "#ffffff", dark: "#000000")

    func text(_ ask: Ask) -> String {
        String(decoding: ask.encoded(), as: UTF8.self)
    }

    @Test func theGroundsCodeIsDrawnOnGoWithEachAskThatBringsColours() {
        #expect(
            text(.colours(file: "f1", grounds: grounds))
                == ##"{"file":"f1","grounds":{"dark":"#000000","light":"#ffffff"},"type":"colours"}"##
        )
        #expect(
            text(.blocks(file: "p1", revision: 3, grounds: grounds))
                == ##"{"file":"p1","grounds":{"dark":"#000000","light":"#ffffff"},"revision":3,"type":"blocks"}"##
        )
        #expect(text(.blocks(file: "p1")) == ##"{"file":"p1","type":"blocks"}"##)
        #expect(
            text(.history(session: "s1", count: 40, grounds: grounds))
                == ##"{"count":40,"grounds":{"dark":"#000000","light":"#ffffff"},"session":"s1","type":"history"}"##
        )
    }

    @Test func aFileSColoursAreReadAsRunsOfBothLooks() throws {
        let message = Data(
            ##"{"type":"colours","file":"f1","units":9,"light":{"inks":["#cf222e","#1f2328"],"runs":[[2,0,1],[7,1]]},"dark":{"inks":["#ff7b72"],"runs":[[9,0]]}}"##
                .utf8)
        guard case .colours(let file, let units, let colours) = try #require(Tell(message)) else {
            Issue.record("not colours")
            return
        }
        #expect(file == "f1")
        #expect(units == 9)
        #expect(colours.units == 9)
        let spans = colours.inked(dark: false).spans
        #expect(
            spans == [
                InkSpan(from: 0, length: 2, ink: "#cf222e", style: 1),
                InkSpan(from: 2, length: 7, ink: "#1f2328", style: 0),
            ])
        #expect(spans[0].bold && !spans[0].underlined)
        #expect(Tell(Data(##"{"type":"no-colours","file":"f1"}"##.utf8)) == .noColours(file: "f1"))
        // A skin's look still reads as one.
        let look =
            ##"{"accent":"#111111","needsYou":"#222222","finished":"#333333","working":"#444444","idle":"#555555"}"##
        #expect(Tell(Data(##"{"type":"look","light":\##(look),"dark":\##(look)}"##.utf8)) != nil)
    }

    @Test func whatWasSaidAndAPageSCodeCarryTheirColours() throws {
        let history = Data(
            ##"{"type":"history","session":"s1","conversation":"c","from":0,"total":1,"parts":[{"part":"said","text":"```rust\nfn a() {}\n```","code":[{"text":"fn a() {}","light":{"inks":["#cf222e"],"runs":[[9,0]]},"dark":{"inks":["#ff7b72"],"runs":[[9,0]]}}]}]}"##
                .utf8)
        guard case .history(_, _, _, _, let parts, _) = try #require(Tell(history)) else {
            Issue.record("not history")
            return
        }
        #expect(parts[0].code?.first?.text == "fn a() {}")
        #expect(parts[0].code?.first?.colours.dark.inks == ["#ff7b72"])
        let blocks = Data(
            ##"{"type":"blocks","file":"p1","revision":2,"title":"T","titled":false,"undo":false,"redo":false,"blocks":[{"id":"a1","kind":"code","language":"rust","text":"fn a() {}","colours":{"light":{"inks":["#cf222e"],"runs":[[9,0]]},"dark":{"inks":["#ff7b72"],"runs":[[9,0]]}}}]}"##
                .utf8)
        guard case .blocks(_, let page) = try #require(Tell(blocks)) else {
            Issue.record("not blocks")
            return
        }
        let block = try #require(page.blocks?.first)
        #expect(block.colours?.units == 9)
        #expect(block.colouredAs == "fn a() {}")
    }

    @Test func whatIsTypedSinceIsInTheTextSOwnColourAndWhatIsEitherSideKeepsItsColours() {
        // "let x = 1;" as `let`, ` x = `, `1`, `;`.
        let inked = Inked(
            inks: ["#aa0000", "#00aa00", "#0000aa"],
            runs: [
                InkRun(length: 3, ink: 0), InkRun(length: 5, ink: 1), InkRun(length: 1, ink: 2),
                InkRun(length: 1, ink: 1),
            ])
        let before = "let x = 1;"
        #expect(inked.spans(over: before, colouredAs: before) == inked.spans)
        // "42" typed in place of "1".
        let typed = inked.spans(over: "let x = 42;", colouredAs: before)
        #expect(
            typed == [
                InkSpan(from: 0, length: 3, ink: "#aa0000", style: 0),
                InkSpan(from: 3, length: 5, ink: "#00aa00", style: 0),
                InkSpan(from: 8, length: 2, ink: nil, style: 0),
                InkSpan(from: 10, length: 1, ink: "#00aa00", style: 0),
            ])
        // A letter taken out of `let` shortens it, and the rest moves back.
        let cut = inked.spans(over: "lt x = 1;", colouredAs: before)
        #expect(cut.first == InkSpan(from: 0, length: 2, ink: "#aa0000", style: 0))
        #expect(cut.last == InkSpan(from: 8, length: 1, ink: "#00aa00", style: 0))
        #expect(cut.reduce(0) { $0 + $1.length } == 9)
        // Runs of another text give none.
        #expect(inked.spans(over: before, colouredAs: "other") == [])
        // A letter beyond one unit counts as a text view counts it.
        let wide = inked.spans(over: "let 😀x = 1;", colouredAs: before)
        #expect(wide.reduce(0) { $0 + $1.length } == "let 😀x = 1;".utf16.count)
    }
}
