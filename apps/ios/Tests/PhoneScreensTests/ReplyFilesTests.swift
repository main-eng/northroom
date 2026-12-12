import Testing
@testable import PhoneScreens

struct ReplyFilesTests {
    @Test func fileReferencesIgnoreWebLinksAndTraversalAndKeepSpaces() {
        let text = """
        See [sales](Reports/Market%20Study.pdf), `Deck one.pptx`, and data.csv.
        Ignore https://example.com/bad.pdf and ../private.txt.
        `Deck one.pptx`
        """
        #expect(ReplyFiles.paths(in: text) == ["Reports/Market Study.pdf", "Deck one.pptx", "data.csv"])
    }
}
