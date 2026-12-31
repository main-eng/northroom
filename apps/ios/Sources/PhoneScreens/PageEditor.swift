import PhoneLink
import SwiftUI

/// A page (Markdown) typed in as it is laid out, as the computer's page is (ADR-0016): headings,
/// paragraphs, lists, to-dos, quotes, code and tables, each block's words typed where they show,
/// in the system's own text views. The computer reads the page and makes every step
/// (`PageModel`); this device reads no Markdown.
struct PageEditor: View {
    let item: Item
    @Environment(Phone.self) private var phone
    @Environment(\.scenePhase) private var scenePhase
    @State private var page: PageModel?

    var body: some View {
        Group {
            if let page, page.revision != nil {
                BlocksView(page: page, file: item.id)
                    .safeAreaInset(edge: .top, spacing: 0) {
                        if page.unsaved {
                            Unsaved(words: "The computer could not save this. Copy what you typed before you quit the app.")
                        }
                    }
            } else {
                ProgressView()
            }
        }
        .task(id: item.id) {
            page = phone.openTypedPage(item.id)
            // A change someone else makes to the file shows while the page is open: the computer
            // says so, and one from before is asked.
            while !Task.isCancelled, !phone.tellsOfPages {
                try? await Task.sleep(for: Phone.pageLook)
                phone.lookAgain(at: item.id)
            }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase != .active { phone.sendBatches(of: item.id, paused: true) }
        }
        .onDisappear { phone.closeTypedPage(item.id) }
    }
}

/// How words are set, as the computer's page sets them, a little larger for a phone held
/// nearer the eye (`PageLook.scale`), and larger again with the person's text size.
struct WordsLook: Equatable {
    var size: Double
    var weight: Double
    var mono = false
    /// The line's height, as a multiple of `size`.
    var line: Double
    var muted = false
    var struck = false
    /// The theme's own face, by its file's name (`Gallery`), in the app's place.
    var face: String?

    /// The computer's page sets body text at 15 points; a phone's reads best at 17, the size
    /// the system's body text is.
    static let scale = 17.0 / 15.0

    static let body = WordsLook(size: 15 * scale, weight: 400, line: 24.0 / 15)
    static let title = WordsLook(size: 32 * scale, weight: 700, line: 38.4 / 32)
    static let code = WordsLook(size: 13 * scale, weight: 400, mono: true, line: 20.15 / 13)
    static let cell = WordsLook(size: 13 * scale, weight: 400, line: 21.0 / 13)

    static func heading(_ level: Int) -> WordsLook {
        let size: Double = level == 1 ? 28 : level == 2 ? 22 : 18
        return WordsLook(size: size * scale, weight: 600, line: 1.3)
    }
}

/// A list item's marker: its slot is this wide, a level in is this far.
private let markerWidth = 24.0 * WordsLook.scale

/// The blocks of a page, one under another.
private struct BlocksView: View {
    let page: PageModel
    let file: String

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    TitleRow(page: page, file: file)
                    ForEach(Array(page.blocks.enumerated()), id: \.element.id) { at, block in
                        BlockRow(page: page, file: file, block: block, first: at == 0)
                            .id(block.id)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 40)
            }
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: page.asked) { _, asked in
                guard let block = asked?.spot.block else { return }
                reader.scrollTo(block)
            }
        }
    }
}

private struct TitleRow: View {
    let page: PageModel
    let file: String
    @Environment(\.skin) private var skin

    var body: some View {
        var look = WordsLook.title
        look.face = skin.dress?.heading
        return WordsField(
            page: page, file: file, spot: .title, words: Words(text: page.title), look: look,
            editable: page.titled
        )
        .accessibilityAddTraits(.isHeader)
        .padding(.top, 16)
        .padding(.bottom, 8)
    }
}

/// One block, drawn as its kind is.
private struct BlockRow: View {
    let page: PageModel
    let file: String
    let block: Block
    let first: Bool
    @Environment(Phone.self) private var phone

    var body: some View {
        switch block.kind {
        case .paragraph, .unknown:
            words(.body).padding(.vertical, 1)
        case .heading:
            words(.heading(block.level ?? 1))
                .accessibilityAddTraits(.isHeader)
                .padding(.top, first ? 0 : 12)
                .padding(.vertical, 1)
        case .bullet, .numbered, .todo: listItem
        case .quote:
            HStack(alignment: .top, spacing: 14) {
                Rectangle().frame(width: 3).foregroundStyle(.primary)
                words(.body)
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(.vertical, 1)
        case .code where Mermaid.names(block.language):
            DiagramBlock(source: block.text ?? "") { source }.padding(.vertical, 6)
        case .code, .html: source.padding(.vertical, 6)
        case .divider:
            Divider().padding(.vertical, 10)
        case .table:
            TableBlock(page: page, file: file, block: block).padding(.vertical, 6)
        case .media:
            Label(block.caption ?? "", systemImage: "photo")
                .foregroundStyle(.secondary)
                .padding(.vertical, 6)
        case .player:
            Label("Plays on the computer", systemImage: "play.rectangle")
                .foregroundStyle(.secondary)
                .padding(.vertical, 6)
        }
    }

    /// A code or HTML block's source, typed as it is written.
    private var source: some View {
        WordsField(
            page: page, file: file, spot: .words(block.id), words: block.words, look: .code,
            editable: true, colours: block.colours, colouredAs: block.colouredAs
        )
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(Ground.pageCode, in: RoundedRectangle(cornerRadius: 6))
    }

    private func words(_ look: WordsLook) -> some View {
        WordsField(
            page: page, file: file, spot: .words(block.id), words: block.words, look: look,
            editable: true)
    }

    private var done: Bool { block.kind == .todo && block.checked == true }

    private var listItem: some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            marker.frame(width: markerWidth)
            WordsField(
                page: page, file: file, spot: .words(block.id), words: block.words,
                look: WordsLook(
                    size: WordsLook.body.size, weight: 400, line: WordsLook.body.line, muted: done,
                    struck: done),
                editable: true)
        }
        .padding(.leading, Double(block.indent ?? 0) * markerWidth)
        .padding(.vertical, 1)
    }

    @ViewBuilder private var marker: some View {
        switch block.kind {
        case .todo:
            Button {
                page.tick(block.id)
                phone.stepped(in: file)
            } label: {
                Image(systemName: done ? "checkmark.square.fill" : "square")
                    .foregroundStyle(done ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("To-do")
            .accessibilityValue(done ? "Done" : "Not done")
        case .numbered:
            Text("\(block.number ?? 1).").monospacedDigit()
        default:
            Text("•").accessibilityHidden(true)
        }
    }
}

/// A table of a page: each cell typed in where it stands; one wider than the screen is dragged
/// sideways.
struct TableBlock: View {
    let page: PageModel
    let file: String
    let block: Block

    var body: some View {
        ScrollView(.horizontal) {
            Grid(alignment: .leading, horizontalSpacing: 0, verticalSpacing: 0) {
                ForEach(Array((block.rows ?? []).enumerated()), id: \.offset) { row, cells in
                    GridRow {
                        ForEach(Array(cells.enumerated()), id: \.offset) { column, words in
                            CellRoom(widest: 240) {
                                WordsField(
                                    page: page, file: file,
                                    spot: .cell(block.id, BlockCell(row: row, column: column)),
                                    words: words,
                                    look: WordsLook(
                                        size: WordsLook.cell.size, weight: row == 0 ? 600 : 400,
                                        line: WordsLook.cell.line),
                                    editable: true
                                )
                            }
                            .frame(minWidth: 90, alignment: .leading)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 6)
                            // Its lines go round the whole row, however tall the cell beside it.
                            .frame(maxHeight: .infinity, alignment: .top)
                            .overlay { Rectangle().stroke(.quaternary, lineWidth: 1) }
                        }
                    }
                }
            }
            .fixedSize()
        }
    }
}

#if canImport(UIKit)
    import UIKit

    /// The words at one spot of a page, typed in a text view of the system's own: its
    /// selection, keyboard, autocorrection, dictation and VoiceOver, in the page's faces.
    private struct WordsField: UIViewRepresentable {
        let page: PageModel
        let file: String
        let spot: Spot
        let words: Words
        let look: WordsLook
        let editable: Bool
        /// A code block's colours, and the source they are of.
        var colours: CodeColours? = nil
        var colouredAs: String? = nil
        @Environment(Phone.self) private var phone
        @Environment(\.dynamicTypeSize) private var typeSize
        @Environment(\.colorScheme) private var scheme
        @Environment(\.skin) private var skin

        func makeCoordinator() -> Coordinator { Coordinator() }

        func makeUIView(context: Context) -> BlockTextView {
            let view = BlockTextView()
            view.isScrollEnabled = false
            view.backgroundColor = .clear
            view.textContainerInset = .zero
            view.textContainer.lineFragmentPadding = 0
            view.delegate = context.coordinator
            view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
            view.smartDashesType = .no
            view.smartQuotesType = .no
            return view
        }

        func updateUIView(_ view: BlockTextView, context: Context) {
            let coordinator = context.coordinator
            coordinator.field = self
            view.isEditable = editable && !page.holding
            view.inputAccessoryView = view.inputAccessoryView ?? PageKeys.bar(for: view)
            view.onBackspaceAtStart = { coordinator.backspaceAtStart() }
            view.keys = keys
            let shown = Shown(
                words: words, look: look, typeSize: typeSize, colours: colours,
                dark: scheme == .dark, inks: Inks(skin))
            if coordinator.shown != shown {
                let selection = view.selectedRange
                view.attributedText = Attributed.words(
                    words, look: look, traits: view.traitCollection, inks: shown.inks,
                    colours: colours.map { ($0.inked(dark: shown.dark), colouredAs ?? words.text) })
                coordinator.shown = shown
                if view.isFirstResponder {
                    view.selectedRange = NSRange(
                        location: min(selection.location, words.length), length: 0)
                }
                view.typingAttributes = Attributed.plain(
                    look: look, traits: view.traitCollection, inks: shown.inks)
                view.invalidateIntrinsicContentSize()
            }
            if let asked = page.asked, asked.spot == spot {
                if !view.isFirstResponder { view.becomeFirstResponder() }
                view.selectedRange = NSRange(location: min(asked.at, words.length), length: 0)
                DispatchQueue.main.async { if page.asked == asked { page.asked = nil } }
            }
        }

        func sizeThatFits(
            _ proposal: ProposedViewSize, uiView view: BlockTextView, context: Context
        )
            -> CGSize?
        {
            let width = proposal.width ?? 320
            let fitted = view.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude))
            return CGSize(width: width, height: ceil(fitted.height))
        }

        /// What the keyboard's bar offers here.
        private var keys: PageKeys {
            guard case .words(let id) = spot, let at = page.index(of: id) else { return .none }
            return page.blocks[at].isListItem ? .listItem : .words
        }

        /// What a text view shows, to tell when to set it again.
        struct Shown: Equatable {
            var words: Words
            var look: WordsLook
            var typeSize: DynamicTypeSize
            var colours: CodeColours?
            var dark: Bool
            var inks: Inks
        }

        final class Coordinator: NSObject, UITextViewDelegate {
            var field: WordsField?
            var shown: Shown?

            func textView(
                _ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String
            ) -> Bool {
                guard let field, text.contains(where: \.isNewline) else { return true }
                let page = field.page
                switch field.spot {
                case .title:
                    if let first = page.blocks.first(where: \.holdsWords) {
                        page.asked = Caret(.words(first.id), at: 0)
                    }
                    return false
                case .cell(let id, let cell):
                    guard text.count == 1 else {
                        typeOver(
                            range, with: text.replacingOccurrences(of: "\n", with: " "), in: view)
                        return false
                    }
                    let below = Spot.cell(id, BlockCell(row: cell.row + 1, column: cell.column))
                    if page.words(at: below) != nil {
                        page.asked = Caret(below, at: 0)
                    } else {
                        view.resignFirstResponder()
                    }
                    return false
                case .words(let id):
                    guard let at = page.index(of: id), !page.blocks[at].isSource else {
                        return true
                    }
                    split(id, range, lines: text.components(separatedBy: .newlines))
                    return false
                }
            }

            /// Return, or lines pasted: the block splits at each line's end.
            private func split(_ id: String, _ range: NSRange, lines: [String]) {
                guard let field else { return }
                let page = field.page
                var block = id
                var at = range.location
                if let first = lines.first, !first.isEmpty || range.length > 0 {
                    page.type(
                        at: .words(id), from: range.location, to: NSMaxRange(range), text: first)
                    at += first.utf16.count
                } else if range.length > 0 {
                    page.type(at: .words(id), from: range.location, to: NSMaxRange(range), text: "")
                }
                for line in lines.dropFirst() {
                    page.split(block, from: at, to: at)
                    guard let next = page.asked?.spot.block else { break }
                    block = next
                    page.type(at: .words(block), from: 0, to: 0, text: line)
                    at = line.utf16.count
                    page.asked = Caret(.words(block), at: at)
                }
                field.phone.stepped(in: field.file)
            }

            private func typeOver(_ range: NSRange, with text: String, in view: UITextView) {
                guard let field else { return }
                field.page.type(
                    at: field.spot, from: range.location, to: NSMaxRange(range), text: text)
                field.page.asked = Caret(field.spot, at: range.location + text.utf16.count)
                field.phone.stepped(in: field.file)
            }

            func textViewDidChange(_ view: UITextView) {
                guard let field, view.markedTextRange == nil, let before = shown?.words else {
                    return
                }
                let change = TextChange.between(
                    before.text, view.text, caret: view.selectedRange.location)
                guard change.from != change.to || !change.text.isEmpty else { return }
                field.page.type(at: field.spot, from: change.from, to: change.to, text: change.text)
                if let words = field.page.words(at: field.spot) {
                    shown?.words = words
                }
                if view.text.isEmpty {
                    view.typingAttributes = Attributed.plain(
                        look: field.look, traits: view.traitCollection, inks: Inks(field.skin))
                }
                view.invalidateIntrinsicContentSize()
                field.phone.stepped(in: field.file)
            }

            func textViewDidChangeSelection(_ view: UITextView) {
                guard let field, view.isFirstResponder else { return }
                field.page.place = Caret(field.spot, at: view.selectedRange.location)
            }

            func backspaceAtStart() {
                guard let field, case .words(let id) = field.spot else { return }
                field.page.join(id)
                field.phone.stepped(in: field.file)
            }

            /// A kind the block is turned into from the keyboard's bar.
            func turn(into: String) {
                guard let field, case .words(let id) = field.spot else { return }
                field.page.turn(id, into: into)
                field.page.asked = Caret(.words(id), at: field.page.place?.at ?? 0)
                field.phone.stepped(in: field.file)
            }

            func indent(out: Bool) {
                guard let field, case .words(let id) = field.spot else { return }
                field.page.indent(id, out: out)
                field.phone.stepped(in: field.file)
            }
        }
    }

    /// What the bar over the keyboard offers: a block's kind and its depth in a list.
    enum PageKeys {
        case none, words, listItem

        /// The bar for `view`, whose items show as its block allows.
        @MainActor static func bar(for view: BlockTextView) -> UIView {
            let bar = UIToolbar(frame: CGRect(x: 0, y: 0, width: 320, height: 44))
            let turns = PageModel.turns.map { turn in
                UIAction(title: turn.name) { [weak view] _ in view?.turn(into: turn.into) }
            }
            let kind = UIBarButtonItem(
                image: UIImage(systemName: "textformat"), menu: UIMenu(children: turns))
            kind.accessibilityLabel = "Turn into"
            let inward = UIBarButtonItem(
                image: UIImage(systemName: "increase.indent"),
                primaryAction: UIAction { [weak view] _ in view?.indent(out: false) })
            inward.accessibilityLabel = "Indent"
            let outward = UIBarButtonItem(
                image: UIImage(systemName: "decrease.indent"),
                primaryAction: UIAction { [weak view] _ in view?.indent(out: true) })
            outward.accessibilityLabel = "Outdent"
            let done = UIBarButtonItem(
                image: UIImage(systemName: "keyboard.chevron.compact.down"),
                primaryAction: UIAction { [weak view] _ in view?.resignFirstResponder() })
            done.accessibilityLabel = "Hide Keyboard"
            view.barItems = (kind, inward, outward)
            bar.items = [kind, inward, outward, .flexibleSpace(), done]
            bar.sizeToFit()
            return bar
        }
    }

    /// A text view that tells Backspace at its very start, which joins its block to the one
    /// above, and keeps no undo of its own: the page's undo is the computer's.
    final class BlockTextView: UITextView {
        var onBackspaceAtStart: (() -> Void)?
        var barItems: (kind: UIBarButtonItem, inward: UIBarButtonItem, outward: UIBarButtonItem)?
        var keys: PageKeys = .none {
            didSet {
                barItems?.kind.isHidden = keys == .none
                barItems?.inward.isHidden = keys != .listItem
                barItems?.outward.isHidden = keys != .listItem
            }
        }
        private let noUndo: UndoManager = {
            let manager = UndoManager()
            manager.disableUndoRegistration()
            return manager
        }()

        override var undoManager: UndoManager? { noUndo }

        override func deleteBackward() {
            if selectedRange == NSRange(location: 0, length: 0), let back = onBackspaceAtStart {
                back()
                return
            }
            super.deleteBackward()
        }

        func turn(into: String) {
            (delegate as? WordsField.Coordinator)?.turn(into: into)
        }

        func indent(out: Bool) {
            (delegate as? WordsField.Coordinator)?.indent(out: out)
        }
    }

    /// Words as attributed text, in the page's faces.
    @MainActor enum Attributed {
        /// How words in `look` are set where nothing marks them.
        static func plain(look: WordsLook, traits: UITraitCollection, inks: Inks)
            -> [NSAttributedString.Key: Any]
        {
            let size = UIFontMetrics(forTextStyle: .body).scaledValue(
                for: look.size, compatibleWith: traits)
            let font =
                look.face.flatMap { Gallery.face(named: $0, size: size) }.map { $0 as UIFont }
                ?? Faces.uiFont(size: size, weight: look.weight, mono: look.mono)
            let paragraph = NSMutableParagraphStyle()
            paragraph.minimumLineHeight = (size * look.line).rounded()
            paragraph.maximumLineHeight = paragraph.minimumLineHeight
            var attributes: [NSAttributedString.Key: Any] = [
                .font: font, .paragraphStyle: paragraph,
                .foregroundColor: look.muted ? inks.muted : inks.text,
                .baselineOffset: (paragraph.minimumLineHeight - font.lineHeight) / 4,
            ]
            if look.struck { attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
            return attributes
        }

        /// `words` set in `look`, and a code block's source in its colours: runs, and the source
        /// they are of.
        static func words(
            _ words: Words, look: WordsLook, traits: UITraitCollection, inks: Inks,
            colours: (inked: Inked, of: String)? = nil
        ) -> NSAttributedString {
            let plain = plain(look: look, traits: traits, inks: inks)
            let text = NSMutableAttributedString(string: words.text, attributes: plain)
            if let colours, let font = plain[.font] as? UIFont {
                let spans = colours.inked.spans(over: words.text, colouredAs: colours.of)
                let bold = Faces.uiFont(size: font.pointSize, weight: 700, mono: look.mono)
                CodeInk.apply(spans, to: text, fonts: (font, bold), ink: inks.text)
            }
            let size = UIFontMetrics(forTextStyle: .body).scaledValue(
                for: look.size, compatibleWith: traits)
            for mark in words.marks {
                let range = NSRange(location: mark.from, length: mark.to - mark.from)
                guard mark.from >= 0, NSMaxRange(range) <= text.length, range.length > 0 else {
                    continue
                }
                text.addAttributes(marked(mark, look: look, size: size, inks: inks), range: range)
            }
            return text
        }

        private static func marked(_ mark: WordMark, look: WordsLook, size: Double, inks: Inks)
            -> [NSAttributedString.Key: Any]
        {
            let weight = mark.bold ? max(look.weight + 200, 700) : look.weight
            var font = Faces.uiFont(
                size: mark.code ? size * 0.92 : size, weight: weight, mono: mark.code || look.mono)
            if mark.italic || mark.image { font = Faces.slanted(font) }
            var attributes: [NSAttributedString.Key: Any] = [.font: font]
            if mark.code { attributes[.backgroundColor] = inks.fill }
            if mark.strike { attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
            if mark.link != nil {
                attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
                attributes[.underlineColor] = inks.text.withAlphaComponent(0.4)
            }
            if mark.image { attributes[.foregroundColor] = inks.muted }
            return attributes
        }
    }
#else
    /// Off a phone the words are shown, not typed in.
    private struct WordsField: View {
        let page: PageModel
        let file: String
        let spot: Spot
        let words: Words
        let look: WordsLook
        let editable: Bool
        var colours: CodeColours? = nil
        var colouredAs: String? = nil

        var body: some View {
            Text(words.text)
                .font(Faces.font(size: look.size, weight: look.weight, mono: look.mono))
                .strikethrough(look.struck)
                .foregroundStyle(look.muted ? .secondary : .primary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
#endif
