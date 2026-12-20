import Foundation
import Observation
import PhoneLink

/// Where words are typed in a page: its title, a block's words, or a cell of a table.
public enum Spot: Hashable, Sendable {
    case title
    case words(String)
    case cell(String, BlockCell)

    /// The block the spot is in; `nil` for the title.
    public var block: String? {
        switch self {
        case .title: nil
        case .words(let block), .cell(let block, _): block
        }
    }
}

/// A caret: a spot, and an offset in its words in UTF-16 units.
public struct Caret: Equatable, Sendable {
    public var spot: Spot
    public var at: Int

    public init(_ spot: Spot, at: Int) {
        self.spot = spot
        self.at = at
    }
}

/// A page (Markdown) typed in as it is laid out (docs/phone-link.md, Typing in a page). It
/// holds the blocks the computer last sent, with each step typed here since taken on them at
/// once, and the steps on their way. The computer makes every step itself, by its page editor's
/// own code, and its blocks take the place of these whenever nothing typed here is still on its
/// way, so a step shown here a little differently is shown as the computer made it a moment
/// later. Steps are sent a batch at a time: when typing pauses for `PageModel.pause`, and at
/// once for a step that changes the page's shape.
@Observable
public final class PageModel {
    /// How long typing pauses before what was typed goes, as the computer's page saves a second
    /// after typing stops.
    public static let pause: Duration = .seconds(1)

    public let file: String
    /// The view closed while the computer still owed an answer.
    var closing = false
    /// The revision of the computer's page the blocks are of; `nil` until it has come.
    public private(set) var revision: Int?
    public private(set) var title = ""
    /// Whether the title is typed in: only where the file states it.
    public private(set) var titled = false
    public private(set) var blocks: [Block] = []
    public private(set) var canUndo = false
    public private(set) var canRedo = false
    /// Where the caret is, as the views say.
    public var place: Caret?
    /// Where a view is asked to put the caret, once: after Return, Backspace at a line's start,
    /// or the computer's blocks taking the place of these.
    public var asked: Caret?
    /// Whether the computer said the file is no page that may be typed in: it is shown as its
    /// text instead.
    public var refused = false
    /// Whether an undo or a redo is on its way: typing waits for what it brings.
    public var holding: Bool {
        outbox.contains(where: PageModel.isHistory)
            || sent.contains { PageModel.isHistory($0.steps) }
    }

    /// Batches of steps not sent yet, the last one still gaining steps unless it is an undo.
    private(set) var outbox: [[BlockStep]] = []
    /// Batches sent and not answered yet, in order, to send again after the link comes back.
    private(set) var sent: [(batch: Int, steps: [BlockStep])] = []
    /// Whether the last batch in the outbox is to go at once.
    private(set) var due = false
    private var batches = 0
    private var named = 0
    /// What new blocks are named here start with: never a computer's id, which is hex.
    private let prefix = "n" + UUID().uuidString.prefix(6).lowercased() + "-"

    public init(file: String) {
        self.file = file
    }

    private static func isHistory(_ steps: [BlockStep]) -> Bool {
        steps == [.undo] || steps == [.redo]
    }

    /// The block named `id`, and where it is.
    public func index(of id: String) -> Int? {
        blocks.firstIndex { $0.id == id }
    }

    /// The words at `spot` now.
    public func words(at spot: Spot) -> Words? {
        switch spot {
        case .title: return Words(text: title)
        case .words(let id): return index(of: id).map { blocks[$0].words }
        case .cell(let id, let cell):
            guard let at = index(of: id), let rows = blocks[at].rows,
                rows.indices.contains(cell.row),
                rows[cell.row].indices.contains(cell.column)
            else { return nil }
            return rows[cell.row][cell.column]
        }
    }

    // MARK: What the person does

    /// Types `text` over `from..<to` of the words at `spot`.
    public func type(at spot: Spot, from: Int, to: Int, text: String) {
        switch spot {
        case .title:
            title = Words(text: title).typed(from: from, to: to, text: text).text
            queue(.title(from: from, to: to, text: text), shape: false)
        case .words(let id):
            guard let at = index(of: id) else { return }
            if blocks[at].isSource {
                blocks[at].text =
                    Words(text: blocks[at].text ?? "").typed(from: from, to: to, text: text).text
            } else {
                blocks[at].words = blocks[at].words.typed(from: from, to: to, text: text)
            }
            queue(.type(block: id, from: from, to: to, text: text), shape: false)
        case .cell(let id, let cell):
            guard let at = index(of: id), let words = words(at: spot) else { return }
            blocks[at].rows?[cell.row][cell.column] = words.typed(from: from, to: to, text: text)
            queue(.type(block: id, cell: cell, from: from, to: to, text: text), shape: false)
        }
    }

    /// Return with `from..<to` of block `id` chosen: the block splits as the computer splits it
    /// (`Page::split`), and the caret goes to the line it opens.
    public func split(_ id: String, from: Int, to: Int) {
        guard let at = index(of: id), blocks[at].holdsWords else { return }
        named += 1
        let new = prefix + String(named)
        var block = blocks[at]
        let words = block.words
        if block.isListItem, words.text.isEmpty {
            outdentOrUnlist(at)
            asked = Caret(.words(id), at: 0)
        } else if from == to, from == 0, !words.text.isEmpty {
            blocks.insert(
                PageModel.continuation(of: block, words: Words(text: ""), id: new), at: at)
            asked = Caret(.words(id), at: 0)
        } else {
            block.words = words.cut(from: 0, to: from)
            blocks[at] = block
            let after = words.cut(from: max(from, to), to: words.length)
            blocks.insert(PageModel.continuation(of: block, words: after, id: new), at: at + 1)
            asked = Caret(.words(new), at: 0)
        }
        renumber()
        queue(.split(block: id, from: from, to: to, new: new), shape: true)
    }

    /// Backspace at the start of block `id`: first its look goes (out a level, then plain
    /// words), then it joins the line above, as the computer's `Page::merge_backward` does.
    public func join(_ id: String) {
        guard let at = index(of: id) else { return }
        let block = blocks[at]
        if block.isListItem {
            outdentOrUnlist(at)
            asked = Caret(.words(id), at: 0)
        } else if block.kind != .paragraph, !block.isSource, block.holdsWords {
            blocks[at].kind = .paragraph
            blocks[at].level = nil
            asked = Caret(.words(id), at: 0)
        } else if at > 0 {
            joinAbove(at)
        }
        renumber()
        queue(.join(block: id), shape: true)
    }

    private func joinAbove(_ at: Int) {
        let block = blocks[at]
        let above = blocks[at - 1]
        if above.kind == .divider {
            blocks.remove(at: at - 1)
            asked = Caret(.words(block.id), at: 0)
        } else if !above.holdsWords {
            if block.words.text.isEmpty { blocks.remove(at: at) }
        } else {
            let seam = above.words.length
            blocks[at - 1].words = above.words.joined(with: block.words)
            blocks.remove(at: at)
            asked = Caret(.words(above.id), at: seam)
        }
    }

    /// Ticks or clears the to-do `id`.
    public func tick(_ id: String) {
        guard let at = index(of: id), blocks[at].kind == .todo else { return }
        blocks[at].checked = !(blocks[at].checked ?? false)
        queue(.tick(block: id), shape: true)
    }

    /// The kinds a block's words can be turned into, as the computer's `/` menu lists them, with
    /// what each is called.
    public static let turns: [(into: String, name: String)] = [
        ("paragraph", "Text"), ("heading-1", "Heading 1"), ("heading-2", "Heading 2"),
        ("heading-3", "Heading 3"), ("bullet", "Bulleted list"), ("numbered", "Numbered list"),
        ("todo", "To-do list"), ("quote", "Quote"), ("code", "Code"),
    ]

    /// Turns block `id` into `into`, one of `turns`, keeping its words.
    public func turn(_ id: String, into: String) {
        guard let at = index(of: id), blocks[at].holdsWords else { return }
        var block = blocks[at]
        let words = block.isSource ? Words(text: block.text ?? "") : block.words
        let indent = block.isListItem ? block.indent : nil
        block.level = nil
        block.indent = nil
        block.checked = nil
        switch into {
        case "heading-1", "heading-2", "heading-3":
            block.kind = .heading
            block.level = Int(into.suffix(1))
        case "bullet", "numbered", "todo":
            block.kind = into == "todo" ? .todo : into == "bullet" ? .bullet : .numbered
            block.indent = indent ?? 0
            if into == "todo" { block.checked = false }
        case "quote": block.kind = .quote
        case "code": block.kind = .code
        default: block.kind = .paragraph
        }
        block.words = block.isSource ? Words(text: words.text) : words
        blocks[at] = block
        renumber()
        queue(.turn(block: id, into: into), shape: true)
    }

    /// Tab on list item `id`, or Shift-Tab with `out`: an item nests at most one level below the
    /// item above it, and four levels in.
    public func indent(_ id: String, out: Bool) {
        guard let at = index(of: id), blocks[at].isListItem else { return }
        let indent = blocks[at].indent ?? 0
        let deepest = at > 0 && blocks[at - 1].isListItem ? (blocks[at - 1].indent ?? 0) + 1 : 0
        blocks[at].indent =
            out ? max(indent - 1, 0) : min(indent + 1, deepest, PageModel.deepestIndent)
        renumber()
        queue(.indent(block: id, out: out), shape: true)
    }

    /// The deepest a list item nests, as on the computer.
    static let deepestIndent = 4

    /// Takes the last change back.
    public func undo() {
        guard canUndo else { return }
        outbox.append([.undo])
        due = true
    }

    /// Makes the last change taken back again.
    public func redo() {
        guard canRedo else { return }
        outbox.append([.redo])
        due = true
    }

    // MARK: Rules shown at once, as the computer's page editor has them

    /// The block a new line goes on as: a list goes on, anything else starts plain words.
    private static func continuation(of block: Block, words: Words, id: String) -> Block {
        var next = Block(id: id, kind: .paragraph)
        if block.isListItem {
            next.kind = block.kind
            next.indent = block.indent
            if block.kind == .todo { next.checked = false }
        }
        next.words = words
        return next
    }

    private func outdentOrUnlist(_ at: Int) {
        if let indent = blocks[at].indent, indent > 0 {
            blocks[at].indent = indent - 1
        } else {
            blocks[at].kind = .paragraph
            blocks[at].indent = nil
            blocks[at].checked = nil
        }
    }

    /// Numbers the numbered items as the computer does: counting up within an unbroken run of
    /// list items at one depth, and again after anything else.
    private func renumber() {
        var counts: [Int] = []
        for at in blocks.indices {
            guard blocks[at].isListItem else {
                counts = []
                continue
            }
            let depth = blocks[at].indent ?? 0
            counts =
                Array(counts.prefix(depth + 1))
                + Array(repeating: 0, count: max(0, depth + 1 - counts.count))
            if blocks[at].kind == .numbered {
                counts[depth] += 1
                blocks[at].number = counts[depth]
            } else {
                counts[depth] = 0
            }
        }
    }

    // MARK: The link

    private func queue(_ step: BlockStep, shape: Bool) {
        if outbox.isEmpty || outbox.last.map(PageModel.isHistory) == true {
            outbox.append([])
        }
        let last = outbox.count - 1
        if case .type = step, let joined = PageModel.joined(outbox[last].last, step) {
            outbox[last][outbox[last].count - 1] = joined
        } else {
            outbox[last].append(step)
        }
        due = due || shape
    }

    /// Two typing steps as one, when the second goes on where the first left off: a letter typed
    /// after the letters before it, or one of them taken back.
    static func joined(_ first: BlockStep?, _ second: BlockStep) -> BlockStep? {
        guard case .type(let block, let cell, let from, let to, let text)? = first,
            case .type(let next, let nextCell, let nextFrom, let nextTo, let nextText) = second,
            block == next, cell == nextCell
        else { return nil }
        let end = from + text.utf16.count
        if nextFrom == end, nextTo == end {
            return .type(block: block, cell: cell, from: from, to: to, text: text + nextText)
        }
        if nextText.isEmpty, nextTo == end, nextFrom >= from {
            let kept = Words(text: text).cut(from: 0, to: nextFrom - from).text
            return .type(block: block, cell: cell, from: from, to: to, text: kept)
        }
        return nil
    }

    /// Whether a batch should go now: one is waiting and is due, or `paused` says typing has
    /// paused long enough.
    public func hasBatch(paused: Bool) -> Bool {
        !outbox.isEmpty && (due || paused)
    }

    /// The next batch to send, numbered, kept to send again until it is answered.
    public func nextBatch() -> (batch: Int, steps: [BlockStep])? {
        guard !outbox.isEmpty else { return nil }
        let steps = outbox.removeFirst()
        due = !outbox.isEmpty && due
        guard !steps.isEmpty else { return nextBatch() }
        batches += 1
        sent.append((batches, steps))
        return (batches, steps)
    }

    /// The batches on their way when the link ended, to send again: the computer makes none of
    /// them twice.
    public func unanswered() -> [(batch: Int, steps: [BlockStep])] {
        sent
    }

    /// The computer said what the page is. Its blocks take the place of these unless steps typed
    /// here are still to be made there.
    public func take(_ page: PageBlocks) {
        if let batch = page.batch { sent.removeAll { $0.batch <= batch } }
        canUndo = page.undo
        canRedo = page.redo
        titled = page.titled
        guard sent.isEmpty, outbox.isEmpty else { return }
        revision = page.revision
        if title != page.title { title = page.title }
        guard let came = page.blocks else { return }
        if came != blocks { blocks = came }
        if let landing = page.landing, let caret = landed(landing) {
            asked = caret
        }
    }

    /// Where the computer's landing puts the caret, unless the person moved it since.
    private func landed(_ landing: Landed) -> Caret? {
        let caret = Caret(.words(landing.block), at: landing.at)
        guard let place, place != caret else { return nil }
        return place.spot.block == landing.block ? caret : nil
    }
}

extension Words {
    /// The words with `from..<to` typed over with `text`. Typed letters take the marks of the
    /// letter before them (the one after, at the very start), as a text view types and as the
    /// computer puts them.
    public func typed(from: Int, to: Int, text typed: String) -> Words {
        let from = max(0, min(from, length))
        let to = max(from, min(to, length))
        let count = typed.utf16.count
        let delta = count - (to - from)
        let written = (self.text as NSString).replacingCharacters(
            in: NSRange(location: from, length: to - from), with: typed)
        let shown = marks.compactMap { mark -> WordMark? in
            let takes =
                count > 0
                && (from > 0
                    ? mark.from < from && mark.to >= from : mark.from <= to && to < mark.to)
            let start = mark.from < from ? mark.from : takes ? from : max(mark.from, to) + delta
            let end = mark.to > to ? mark.to + delta : takes ? from + count : min(mark.to, from)
            return end > start ? mark.over(start, end) : nil
        }
        return Words(text: written, marks: Words.tidied(shown))
    }

    /// The words `from..<to`.
    public func cut(from: Int, to: Int) -> Words {
        let from = max(0, min(from, length))
        let to = max(from, min(to, length))
        let text = (self.text as NSString).substring(
            with: NSRange(location: from, length: to - from))
        let shown = marks.compactMap { mark -> WordMark? in
            let start = max(mark.from, from) - from
            let end = min(mark.to, to) - from
            return end > start ? mark.over(start, end) : nil
        }
        return Words(text: text, marks: shown)
    }

    /// These words, then `other`.
    public func joined(with other: Words) -> Words {
        let shift = length
        let moved = other.marks.map { $0.over($0.from + shift, $0.to + shift) }
        return Words(text: text + other.text, marks: Words.tidied(marks + moved))
    }

    /// Marks in order, those that touch and look alike made one.
    static func tidied(_ marks: [WordMark]) -> [WordMark] {
        var tidy: [WordMark] = []
        for mark in marks.sorted(by: { $0.from < $1.from }) {
            if let last = tidy.last, last.to == mark.from, last.looksLike(mark) {
                tidy[tidy.count - 1] = last.over(last.from, mark.to)
            } else {
                tidy.append(mark)
            }
        }
        return tidy
    }
}

/// What changed between two texts: the range of the first replaced, and what took its place.
/// Where a change could stand in more than one place ("aa" to "aaa"), the caret after it says
/// which.
public enum TextChange {
    public static func between(_ before: String, _ after: String, caret: Int)
        -> (from: Int, to: Int, text: String)
    {
        let old = Array(before.utf16)
        let new = Array(after.utf16)
        var prefix = 0
        let most = min(old.count, new.count)
        while prefix < most, old[prefix] == new[prefix] { prefix += 1 }
        // The change ends at the caret at the latest.
        let inserted = new.count - old.count
        prefix = min(prefix, max(0, caret - max(inserted, 0)))
        // Different scalars may share either half of a UTF-16 surrogate pair.
        if prefix > 0, UTF16.isLeadSurrogate(new[prefix - 1]) { prefix -= 1 }
        var suffix = 0
        while suffix < most - prefix, old[old.count - 1 - suffix] == new[new.count - 1 - suffix] {
            suffix += 1
        }
        if suffix > 0, UTF16.isTrailSurrogate(new[new.count - suffix]) { suffix -= 1 }
        let text = String(
            utf16CodeUnits: Array(new[prefix..<(new.count - suffix)]),
            count: new.count - suffix - prefix)
        return (prefix, old.count - suffix, text)
    }
}
