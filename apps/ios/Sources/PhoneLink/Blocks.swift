import Foundation

/// A page (Markdown) as the computer reads it into blocks, to type in where it is laid out
/// (docs/phone-link.md, Typing in a page). The computer sends each block's words as they show
/// and the marks over them, and makes every step typed here, so this device reads no Markdown.
public struct PageBlocks: Equatable, Sendable {
    public var revision: Int
    public var title: String
    /// Whether the title is typed in: only where the file states it.
    public var titled: Bool
    /// `nil` when the page is as it was at the revision this device said it has.
    public var blocks: [Block]?
    /// The batch this answers, after an `edit-blocks`.
    public var batch: Int?
    /// Where the caret goes after that batch.
    public var landing: Landed?
    public var undo: Bool
    public var redo: Bool

    public init(
        revision: Int, title: String, titled: Bool, blocks: [Block]?, batch: Int? = nil,
        landing: Landed? = nil, undo: Bool = false, redo: Bool = false
    ) {
        self.revision = revision
        self.title = title
        self.titled = titled
        self.blocks = blocks
        self.batch = batch
        self.landing = landing
        self.undo = undo
        self.redo = redo
    }
}

/// One block of a page, by the id steps name it by.
public struct Block: Decodable, Equatable, Identifiable, Sendable {
    public enum Kind: String, Decodable, Sendable {
        case paragraph, heading, bullet, numbered, todo, quote, code, html, divider, table, media
        case player
        /// A kind a newer computer sends that this version does not know: shown as its words.
        case unknown

        public init(from decoder: Decoder) throws {
            let word = try decoder.singleValueContainer().decode(String.self)
            self = Kind(rawValue: word) ?? .unknown
        }
    }

    public var id: String
    public var kind: Kind
    public var level: Int?
    public var indent: Int?
    public var number: Int?
    public var checked: Bool?
    public var language: String?
    /// The words as they show; a code or HTML block's source as written.
    public var text: String?
    public var marks: [WordMark]?
    /// A table's rows of cells, the first row its headings.
    public var rows: [[Words]]?
    public var caption: String?
    /// A code block's source in its colours, when its fence names a language the computer
    /// colours and this device said what it draws code on.
    public var colours: CodeColours?
    /// The source the colours are of, as the computer sent it: what is typed here since keeps
    /// the colours either side of it (`Inked.spans(over:colouredAs:)`).
    public var colouredAs: String?

    public init(
        id: String, kind: Kind, level: Int? = nil, indent: Int? = nil, number: Int? = nil,
        checked: Bool? = nil, language: String? = nil, text: String? = nil,
        marks: [WordMark]? = nil, rows: [[Words]]? = nil, caption: String? = nil
    ) {
        self.id = id
        self.kind = kind
        self.level = level
        self.indent = indent
        self.number = number
        self.checked = checked
        self.language = language
        self.text = text
        self.marks = marks
        self.rows = rows
        self.caption = caption
    }

    /// Whether the block's words are its source, typed as written, a line break and all.
    public var isSource: Bool { kind == .code || kind == .html }

    /// Whether the block is a list item: a bullet, a numbered item or a to-do.
    public var isListItem: Bool { kind == .bullet || kind == .numbered || kind == .todo }

    /// Whether the block holds words that are typed in.
    public var holdsWords: Bool {
        switch kind {
        case .paragraph, .heading, .bullet, .numbered, .todo, .quote, .code, .html: true
        case .divider, .table, .media, .player, .unknown: false
        }
    }

    /// The block's words and their marks.
    public var words: Words {
        get { Words(text: text ?? "", marks: marks ?? []) }
        set {
            text = newValue.text
            marks = newValue.marks.isEmpty ? nil : newValue.marks
        }
    }
}

/// Words as they show, and the marks over them.
public struct Words: Decodable, Equatable, Sendable {
    public var text: String
    public var marks: [WordMark]

    public init(text: String, marks: [WordMark] = []) {
        self.text = text
        self.marks = marks
    }

    private enum CodingKeys: String, CodingKey { case text, marks }

    public init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        text = try fields.decodeIfPresent(String.self, forKey: .text) ?? ""
        marks = try fields.decodeIfPresent([WordMark].self, forKey: .marks) ?? []
    }

    /// How many UTF-16 units the words are, as offsets count them.
    public var length: Int { text.utf16.count }
}

/// A stretch of words, `from..<to` in UTF-16 units, and how it is marked.
public struct WordMark: Decodable, Equatable, Sendable {
    public var from: Int
    public var to: Int
    public var bold: Bool
    public var italic: Bool
    public var strike: Bool
    public var code: Bool
    public var link: String?
    public var image: Bool

    public init(
        from: Int, to: Int, bold: Bool = false, italic: Bool = false, strike: Bool = false,
        code: Bool = false, link: String? = nil, image: Bool = false
    ) {
        self.from = from
        self.to = to
        self.bold = bold
        self.italic = italic
        self.strike = strike
        self.code = code
        self.link = link
        self.image = image
    }

    private enum CodingKeys: String, CodingKey {
        case from, to, bold, italic, strike, code, link, image
    }

    public init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        from = try fields.decode(Int.self, forKey: .from)
        to = try fields.decode(Int.self, forKey: .to)
        bold = try fields.decodeIfPresent(Bool.self, forKey: .bold) ?? false
        italic = try fields.decodeIfPresent(Bool.self, forKey: .italic) ?? false
        strike = try fields.decodeIfPresent(Bool.self, forKey: .strike) ?? false
        code = try fields.decodeIfPresent(Bool.self, forKey: .code) ?? false
        link = try fields.decodeIfPresent(String.self, forKey: .link)
        image = try fields.decodeIfPresent(Bool.self, forKey: .image) ?? false
    }

    /// The same marks over `from..<to`.
    public func over(_ from: Int, _ to: Int) -> WordMark {
        var mark = self
        mark.from = from
        mark.to = to
        return mark
    }

    /// Whether `other` marks words the same way.
    public func looksLike(_ other: WordMark) -> Bool {
        (bold, italic, strike, code, link, image)
            == (other.bold, other.italic, other.strike, other.code, other.link, other.image)
    }
}

/// Where the caret goes: a block, and an offset in its words.
public struct Landed: Decodable, Equatable, Sendable {
    public var block: String
    public var at: Int

    public init(block: String, at: Int) {
        self.block = block
        self.at = at
    }
}

/// One step typed in a page, on its blocks as the step before left them. Offsets are UTF-16
/// units of the words as they show.
public enum BlockStep: Equatable, Sendable {
    /// `from..<to` of a block's words, or of the cell at `cell` (row, column) of a table, typed
    /// over with `text`.
    case type(block: String, cell: BlockCell? = nil, from: Int, to: Int, text: String)
    /// Return with `from..<to` chosen; the block it makes is named `new`.
    case split(block: String, from: Int, to: Int, new: String)
    /// Backspace at the start of a block.
    case join(block: String)
    case tick(block: String)
    /// The block turned into another kind: `paragraph`, `heading-1` to `heading-3`, `bullet`,
    /// `numbered`, `todo`, `quote`, `code`, `divider` or `table`.
    case turn(block: String, into: String)
    /// Tab on a list item, or Shift-Tab with `out`.
    case indent(block: String, out: Bool)
    case title(from: Int, to: Int, text: String)
    case undo
    case redo

    /// The step as the JSON the computer reads.
    var fields: [String: Any] {
        switch self {
        case .type(let block, let cell, let from, let to, let text):
            var step: [String: Any] = [
                "do": "type", "block": block, "from": from, "to": to, "text": text,
            ]
            if let cell { step["cell"] = [cell.row, cell.column] }
            return step
        case .split(let block, let from, let to, let new):
            return ["do": "split", "block": block, "from": from, "to": to, "new": new]
        case .join(let block): return ["do": "join", "block": block]
        case .tick(let block): return ["do": "tick", "block": block]
        case .turn(let block, let into): return ["do": "turn", "block": block, "into": into]
        case .indent(let block, let out): return ["do": "indent", "block": block, "out": out]
        case .title(let from, let to, let text):
            return ["do": "title", "from": from, "to": to, "text": text]
        case .undo: return ["do": "undo"]
        case .redo: return ["do": "redo"]
        }
    }
}

/// A cell of a page's table: its row and column, each from 0.
public struct BlockCell: Hashable, Sendable {
    public var row: Int
    public var column: Int

    public init(row: Int, column: Int) {
        self.row = row
        self.column = column
    }
}

extension PageBlocks {
    /// The page `blocks` says, from its JSON.
    struct Wire: Decodable {
        var revision: Int?
        var title: String?
        var titled: Bool?
        var blocks: [Block]?
        var batch: Int?
        var landing: Landed?
        var undo: Bool?
        var redo: Bool?
    }

    init?(_ data: Data) {
        guard let wire = try? JSONDecoder().decode(Wire.self, from: data),
            let revision = wire.revision
        else { return nil }
        // A block's colours are of its source as it came.
        let blocks = wire.blocks?.map { block in
            var block = block
            if block.colours != nil { block.colouredAs = block.text ?? "" }
            return block
        }
        self.init(
            revision: revision, title: wire.title ?? "", titled: wire.titled ?? false,
            blocks: blocks, batch: wire.batch, landing: wire.landing, undo: wire.undo ?? false,
            redo: wire.redo ?? false)
    }
}
