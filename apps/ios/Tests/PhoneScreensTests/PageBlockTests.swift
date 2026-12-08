import Testing

@testable import PhoneScreens

// Run with `swift test`, which needs Xcode.
struct PageBlockTests {
    @Test func aPageReadsAsItsBlocks() {
        let page = """
            # Sorted

            Done in
            two lines.
            - one
              - inside
            1. first
            > quoted
            ---
            ```
            | not | a table |
            ```
            """
        #expect(
            PageBlock.blocks(of: page) == [
                .heading(level: 1, "Sorted"),
                .paragraph("Done in two lines."),
                .bullet("one", depth: 0),
                .bullet("inside", depth: 1),
                .numbered("1.", "first", depth: 0),
                .quote("quoted"),
                .rule,
                .code("| not | a table |"),
            ])
    }

    @Test func rowsBetweenBarsAreATable() {
        let page = """
            Three need a category:
            | Date | Payee | Amount |
            |:-----|-------|-------:|
            | Dec 3 | SQ *AUSTIN HARDW | $84.12 |
            | Dec 4 |  | $250.00 |
            Tell me each.
            """
        #expect(
            PageBlock.blocks(of: page) == [
                .paragraph("Three need a category:"),
                .table([
                    ["Date", "Payee", "Amount"],
                    ["Dec 3", "SQ *AUSTIN HARDW", "$84.12"],
                    ["Dec 4", "", "$250.00"],
                ]),
                .paragraph("Tell me each."),
            ])
    }
}
