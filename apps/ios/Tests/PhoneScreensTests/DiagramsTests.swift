import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// Diagrams drawn where their source is written: which blocks are one, and what they are drawn on.
struct DiagramsTests {
    @Test func aClosedFenceThatNamesMermaidIsADiagramAndOneStillWrittenIsCode() {
        let said = """
            So:
            ```mermaid
            flowchart TD
             A --> B
            ```
            ```swift
            let a = 1
            ```
            ```mermaid title="Next"
            pie
            ```
            ```mermaid
            flowchart LR
            """
        #expect(
            PageBlock.blocks(of: said) == [
                .paragraph("So:"),
                .diagram("flowchart TD\n A --> B"),
                .code("let a = 1"),
                .diagram("pie"),
                .code("flowchart LR"),
            ])
        #expect(!Mermaid.names("mermaidjs") && !Mermaid.names(nil) && !Mermaid.names(""))
    }

    @Test func aDiagramIsDrawnOnTheThemesGroundInItsWordsOrOnTheSystemsInItsOwn() {
        let plain = Ground.pageCode.papers(in: nil)
        #expect(plain.light == Paper(ground: Ground.pageCode.grounds(in: nil).light, ink: "#000000"))
        #expect(plain.dark == Paper(ground: Ground.pageCode.grounds(in: nil).dark, ink: "#ffffff"))
        func look(_ colors: [String: String]) -> Look {
            Look(
                accent: "#0000ff", needsYou: "#ffaa00", finished: "#00ff00", working: "#0000ff", idle: "#888888",
                dress: Dress(colors: colors))
        }
        // The dark look's theme does not say what its words are in: that look is the system's.
        let papers = Ground.screen.papers(
            in: Looks(
                light: look(["ground": "#f0e0d0ff", "foreground": "#20100080"]), dark: look(["ground": "#101010ff"])))
        #expect(papers.light.ground == "#f0e0d0")
        #expect(papers.light.ink == "#887868")
        #expect(papers.dark == Paper(ground: Ground.screen.grounds(in: nil).dark, ink: "#ffffff"))
    }

    @Test func thePageThatHoldsADiagramRunsNothingAndAsksForNothing() {
        let page = DrawnSVG.page(of: "<svg id=\"one\"></svg>", zooms: false)
        #expect(page.contains("<svg id=\"one\"></svg>") && page.contains("default-src 'none'"))
        #expect(!page.contains("<script"))
    }
}

#if os(macOS)
    /// A diagram asked for over a real link.
    @MainActor
    @Suite(.serialized)
    struct AskedDiagramsTests {
        private func until(_ what: @autoclosure () async -> Bool, for seconds: Double = 6) async -> Bool {
            let end = Date().addingTimeInterval(seconds)
            while Date() < end {
                if await what() { return true }
                try? await Task.sleep(for: .milliseconds(10))
            }
            return await what()
        }

        @Test func aDiagramIsAskedForOnceAndKeptAndOneNeverAnsweredIsAskedForAgain() async throws {
            let computer = try await StandInComputer(files: [:])
            let phone = Phone(
                keep: Keep(store: try #require(UserDefaults(suiteName: UUID().uuidString)), key: Link.newSecret()))
            await phone.pair(link: await computer.pairing)
            try #require(phone.state == .connected)
            let key = phone.diagram("flowchart TD\n A --> B", on: .saidCode)
            phone.askDiagram(key)
            phone.askDiagram(key)
            #expect(await until(phone.diagrams[key] == .drawn(StandInComputer.sketches)))
            phone.askDiagram(key)
            let bad = phone.diagram("no diagram", on: .saidCode)
            phone.askDiagram(bad)
            #expect(await until(phone.diagrams[bad] == .refused("Not a diagram")))
            #expect(await computer.asked.filter { $0 == "diagram" }.count == 2)

            await computer.hold(true)
            let late = phone.diagram("flowchart TD\n C --> D", on: .saidCode)
            phone.askDiagram(late)
            #expect(phone.diagrams[late] != nil)
            await phone.rest()
            #expect(phone.diagrams[late] == nil)
            await computer.hold(false)
            await phone.wake()
            #expect(await until(phone.state == .connected))
            phone.askDiagram(late)
            #expect(await until(phone.diagrams[late] == .drawn(StandInComputer.sketches)))
            #expect(phone.diagrams[key] == .drawn(StandInComputer.sketches))
            await computer.close()
        }
    }
#endif
