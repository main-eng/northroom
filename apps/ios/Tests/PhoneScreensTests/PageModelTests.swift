import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

// Run with `swift test`, which needs Xcode.
struct PageModelTests {
    /// A page the computer sent: a paragraph with a bold word, a to-do, and a numbered item.
    func opened() -> PageModel {
        let page = PageModel(file: "notes")
        page.take(
            PageBlocks(
                revision: 1, title: "Notes", titled: true,
                blocks: [
                    Block(
                        id: "a1", kind: .paragraph, text: "Make it bold",
                        marks: [WordMark(from: 8, to: 12, bold: true)]),
                    Block(id: "b2", kind: .todo, indent: 0, checked: false, text: "milk and eggs"),
                    Block(id: "c3", kind: .numbered, indent: 0, number: 1, text: "first"),
                ]))
        return page
    }

    @Test func typedLettersTakeTheMarksOfTheLetterBefore() {
        let words = Words(text: "Make it bold", marks: [WordMark(from: 8, to: 12, bold: true)])
        #expect(
            words.typed(from: 12, to: 12, text: "er").marks == [
                WordMark(from: 8, to: 14, bold: true)
            ])
        #expect(
            words.typed(from: 8, to: 8, text: "so ").marks == [
                WordMark(from: 11, to: 15, bold: true)
            ])
        // At the very start, the letter after; a whole marked word typed over takes its marks.
        let bold = Words(text: "bold", marks: [WordMark(from: 0, to: 4, bold: true)])
        #expect(
            bold.typed(from: 0, to: 0, text: "x").marks == [WordMark(from: 0, to: 5, bold: true)])
        #expect(words.typed(from: 7, to: 12, text: "").marks.isEmpty)
        #expect(words.typed(from: 7, to: 12, text: "").text == "Make it")
        // A letter past the basic plane counts two.
        #expect(Words(text: "a🙂b").typed(from: 3, to: 4, text: "c").text == "a🙂c")
    }

    @Test func wordsCutAndJoinKeepTheirMarks() {
        let words = Words(text: "Make it bold", marks: [WordMark(from: 8, to: 12, bold: true)])
        #expect(
            words.cut(from: 10, to: 12)
                == Words(text: "ld", marks: [WordMark(from: 0, to: 2, bold: true)]))
        let joined = words.cut(from: 0, to: 10).joined(with: words.cut(from: 10, to: 12))
        #expect(joined == words)
    }

    @Test func aChangeNeverSplitsASurrogatePair() {
        #expect(TextChange.between("a😀b", "a😁b", caret: 3) == (1, 3, "😁"))
        #expect(TextChange.between("😀", "\u{1FA00}", caret: 2) == (0, 2, "\u{1FA00}"))
    }

    @Test func aChangeIsFoundWhereTheCaretSaysWhenItCouldStandInMorePlaces() {
        #expect(TextChange.between("aa", "aaa", caret: 1) == (0, 0, "a"))
        #expect(TextChange.between("aa", "aaa", caret: 3) == (2, 2, "a"))
        #expect(TextChange.between("teh cat", "the cat", caret: 3) == (1, 3, "he"))
        #expect(TextChange.between("abc", "ac", caret: 1) == (1, 2, ""))
    }

    @Test func returnSplitsTheBlockAsTheComputerDoesAndNamesTheNewOne() throws {
        let page = opened()
        page.split("b2", from: 4, to: 4)
        let new = try #require(page.asked?.spot.block)
        #expect(page.blocks.map(\.id) == ["a1", "b2", new, "c3"])
        #expect(page.blocks[2].kind == .todo && page.blocks[2].text == " and eggs")
        #expect(page.blocks[1].text == "milk")
        // Return in the empty item it makes takes it out of the list.
        page.type(at: .words(new), from: 0, to: 9, text: "")
        page.split(new, from: 0, to: 0)
        #expect(page.blocks[2].kind == .paragraph)
        // Return at a line's start opens a line above it.
        page.split("c3", from: 0, to: 0)
        #expect(page.blocks[4].id == "c3" && page.blocks[3].kind == .numbered)
        #expect(Array(page.blocks.map(\.number)[3...4]) == [1, 2])
        #expect(page.asked == Caret(.words("c3"), at: 0))
    }

    @Test func backspaceAtALineStartFirstTakesItsLookThenJoinsTheLineAbove() {
        let page = opened()
        page.join("c3")
        #expect(page.blocks[2].kind == .paragraph)
        page.join("c3")
        #expect(page.blocks.map(\.id) == ["a1", "b2"])
        #expect(page.blocks[1].text == "milk and eggsfirst")
        #expect(page.asked == Caret(.words("b2"), at: 13))
    }

    @MainActor @Test func leavingAPageKeepsTheBatchUntilTheComputerConfirmsIt() {
        let phone = Phone()
        let page = opened()
        phone.typedPages[page.file] = page
        page.type(at: .words("a1"), from: 0, to: 0, text: "Save ")
        phone.closeTypedPage(page.file)
        #expect(phone.typedPages[page.file] === page)
        #expect(page.unanswered().count == 1)
        phone.refusedBlocks(page.file)
        #expect(!page.refused && phone.notice != nil)
        phone.resumeTypedPages()
        #expect(page.unanswered().count == 1)
        let answer = PageBlocks(
            revision: 2, title: "Notes", titled: true, blocks: page.blocks, batch: 1)
        phone.tookBlocks(answer, of: page.file)
        #expect(phone.typedPages[page.file] == nil)
    }

    @MainActor @Test func anAnswerDuringTypingDoesNotSplitTheWordIntoTwoUndoSteps() {
        let phone = Phone()
        let page = opened()
        phone.typedPages[page.file] = page
        page.tick("b2")
        phone.stepped(in: page.file)
        page.type(at: .words("a1"), from: 0, to: 0, text: "F")
        phone.stepped(in: page.file)
        phone.tookBlocks(
            PageBlocks(revision: 2, title: "Notes", titled: true, blocks: [], batch: 1),
            of: page.file)
        #expect(page.unanswered().isEmpty)
        #expect(page.hasBatch(paused: true))
        phone.closeTypedPage(page.file)
        #expect(page.unanswered().map(\.batch) == [2])
    }

    @MainActor @Test func aSecondChangeWaitsUntilTheFirstIsSaved() {
        let phone = Phone()
        let page = opened()
        phone.typedPages[page.file] = page
        page.type(at: .words("a1"), from: 0, to: 0, text: "First ")
        phone.sendBatches(of: page.file, paused: true)
        page.tick("b2")
        phone.closeTypedPage(page.file)
        #expect(page.unanswered().map(\.batch) == [1])
        #expect(page.hasBatch(paused: true))
        phone.tookBlocks(
            PageBlocks(revision: 2, title: "Notes", titled: true, blocks: [], batch: 1),
            of: page.file)
        #expect(page.unanswered().map(\.batch) == [2])
        #expect(phone.typedPages[page.file] === page)
        phone.tookBlocks(
            PageBlocks(revision: 3, title: "Notes", titled: true, blocks: [], batch: 2),
            of: page.file)
        #expect(phone.typedPages[page.file] == nil)
    }

    @Test func typingGoesAsOneStepOnceItPausesAndAShapeStepGoesAtOnce() throws {
        let page = opened()
        for (at, letter) in ["e", "r", "!"].enumerated() {
            page.type(at: .words("a1"), from: 12 + at, to: 12 + at, text: letter)
        }
        page.type(at: .words("a1"), from: 14, to: 15, text: "")
        #expect(!page.hasBatch(paused: false))
        #expect(page.hasBatch(paused: true))
        page.tick("b2")
        #expect(page.hasBatch(paused: false))
        let (batch, steps) = try #require(page.nextBatch())
        #expect(batch == 1)
        #expect(
            steps == [
                .type(block: "a1", from: 12, to: 12, text: "er"), .tick(block: "b2"),
            ])
        #expect(page.blocks[0].marks == [WordMark(from: 8, to: 14, bold: true)])
        #expect(page.unanswered().map(\.batch) == [1])
    }

    @Test func theComputersBlocksTakeThePlaceOfTheseOnlyWhenNothingTypedIsOnItsWay() throws {
        let page = opened()
        page.type(at: .words("a1"), from: 0, to: 0, text: "## ")
        page.place = Caret(.words("a1"), at: 3)
        let (batch, _) = try #require(page.nextBatch())
        page.type(at: .words("b2"), from: 0, to: 0, text: "x")
        let heading = Block(id: "a1", kind: .heading, level: 2, text: "Make it bold")
        let answer = PageBlocks(
            revision: 2, title: "Notes", titled: true, blocks: [heading], batch: batch,
            landing: Landed(block: "a1", at: 0), undo: true)
        page.take(answer)
        // A step typed after the batch is still to go: the page stays as typed here.
        #expect(page.blocks[0].kind == .paragraph)
        #expect(page.canUndo)
        let (next, _) = try #require(page.nextBatch())
        page.take(
            PageBlocks(
                revision: 3, title: "Notes", titled: true, blocks: [heading], batch: next,
                landing: Landed(block: "a1", at: 0), undo: true))
        #expect(page.blocks == [heading])
        #expect(page.revision == 3)
        #expect(page.asked == Caret(.words("a1"), at: 0))
    }

    @Test func undoGoesAloneAfterWhatWasTypedAndTypingWaitsForIt() throws {
        let page = opened()
        page.take(PageBlocks(revision: 2, title: "Notes", titled: true, blocks: nil, undo: true))
        page.type(at: .words("a1"), from: 0, to: 0, text: "x")
        page.undo()
        #expect(page.holding)
        #expect(page.hasBatch(paused: false))
        #expect(
            try #require(page.nextBatch()).steps == [.type(block: "a1", from: 0, to: 0, text: "x")])
        #expect(try #require(page.nextBatch()).steps == [.undo])
        #expect(page.nextBatch() == nil)
    }

    @Test func aListItemNestsOneLevelBelowTheOneAboveAtMost() {
        let page = opened()
        page.split("b2", from: 13, to: 13)
        let new = page.blocks[2].id
        page.indent(new, out: false)
        page.indent(new, out: false)
        #expect(page.blocks[2].indent == 1)
        page.indent(new, out: true)
        #expect(page.blocks[2].indent == 0)
        page.turn("a1", into: "heading-2")
        #expect(page.blocks[0].kind == .heading && page.blocks[0].level == 2)
        #expect(page.blocks[0].marks == [WordMark(from: 8, to: 12, bold: true)])
    }
}
