import AVKit
import PhoneLink
import SwiftUI

/// One file. A kind the computer shows as pages (a PDF, a document, slides) or as a table (a
/// spreadsheet, a database) is drawn from what the computer says it shows; an HTML file runs as a
/// live page whose requests the computer answers; any other is brought to this device and shown
/// by its kind.
struct FileScreen: View {
    let item: Item
    /// It is a tab of its own, not opened over another.
    var inTab = false
    @Environment(Phone.self) private var phone

    /// The file its live page opened.
    @State private var linked: LinkedFile?

    /// The kinds this device shows from the file's own bytes, with nothing to ask first.
    private static let fetchedKinds: Set<String> = ["video", "audio", "page"]

    /// Whether `item` is named as an HTML file, which a computer that runs live pages runs as one.
    static func isWebPage(_ item: Item) -> Bool {
        ["html", "htm"].contains(item.fileExtension?.lowercased() ?? "")
    }

    var body: some View {
        Group {
            if isModel {
                ModelView(file: item.id, name: item.name)
            } else if case .pages(let width, let height, let count) = phone.paged[item.id] {
                PagesView(file: item.id, pageWidth: width, pageHeight: height, count: count)
            } else if case .sheets(let sheets) = phone.tabled[item.id] {
                TableView(file: item.id, sheets: sheets)
            } else if case .running(let page) = phone.lived[item.id] {
                LivePageView(page: page) { asked in
                    linked = phone.path(of: asked, from: item).map(LinkedFile.init)
                }
                // Its own ground runs to the edges of the screen. The web view keeps what it holds
                // clear of them.
                .ignoresSafeArea(edges: .vertical)
            } else if typedAsLaidOut {
                PageEditor(item: item)
            } else if phone.fetches[item.id] != nil {
                fetched
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onGround()
        .safeAreaInset(edge: .bottom, spacing: 0) { TypeOverBar(file: item.id) }
        .modifier(Alone(inTab: inTab))
        .navigationTitle(item.title)
        .navigationDestination(item: $linked) { LinkedScreen(file: $0) }
        .toolbar { if !inTab { undo } }
        .overlay(alignment: .topTrailing) {
            if inTab { undo.labelStyle(.iconOnly).modifier(Floating()).padding(.horizontal, 12) }
        }
        // What was asked with no link, or as it ended, was never answered.
        .task(id: phone.reached) {
            phone.shown.insert(item.id)
            guard phone.reached > 0, !isAnswered else { return }
            forget()
            if FileScreen.isWebPage(item), phone.runsLivePages {
                phone.openLive(item.id)
                return
            }
            if FileScreen.fetchedKinds.contains(item.kind) {
                phone.fetch(item)
            } else {
                // A 3D model is no kind of page or table, and is never brought here whole.
                if item.kind == "file" { phone.askModel(of: item.id) }
                phone.askPages(of: item.id)
            }
        }
        // Not pages: a picture is fetched, anything else may be a table.
        .onChange(of: phone.paged[item.id]) { _, paged in
            guard paged == .notPaged else { return }
            if item.kind == "image" { phone.fetch(item) } else { phone.askTable(of: item.id) }
        }
        .onChange(of: phone.tabled[item.id]) { _, tabled in
            if tabled == .notTable, !mayBeModel { phone.fetch(item) }
        }
        // No table, and no model either: the file comes whole.
        .onChange(of: phone.modelled[item.id]) { _, modelled in
            if modelled == .notModel, phone.tabled[item.id] == .notTable { phone.fetch(item) }
        }
        // A computer that runs it as no live page sends the file, as an older one does.
        .onChange(of: phone.lived[item.id]) { _, lived in
            if lived == .refused { phone.fetch(item) }
        }
        // A page the computer reads into no blocks is typed in as it is written.
        .onChange(of: phone.typedPages[item.id]?.refused) { _, refused in
            if refused == true { phone.fetch(item) }
        }
        .onDisappear {
            phone.shown.remove(item.id)
            phone.closeLive(item.id)
            forget()
        }
    }

    /// Whether the computer has said how the file is shown, or will: the link asks again for what is on
    /// its way when it ends.
    private var isAnswered: Bool {
        if isModel || typedAsLaidOut || phone.fetches[item.id] != nil { return true }
        if let lived = phone.lived[item.id], lived != .refused { return true }
        if case .pages = phone.paged[item.id] { return true }
        if case .sheets = phone.tabled[item.id] { return true }
        return false
    }

    private func forget() {
        phone.discardChanges(of: item.id)
        phone.discard(item.id)
        phone.discardPages(of: item.id)
        phone.discardTable(of: item.id)
        phone.discardModel(of: item.id)
    }

    /// Takes back the last change made here, once there is one: all a file ever offers.
    @ViewBuilder private var undo: some View {
        if phone.canTakeBack(in: item.id) {
            Button("Undo", systemImage: "arrow.uturn.backward") { phone.takeBack(in: item.id) }
                .disabled(phone.typedPages[item.id]?.holding == true)
        }
    }

    /// Whether the file is a 3D model the computer draws.
    private var isModel: Bool {
        switch phone.modelled[item.id] {
        case nil, .notModel?: false
        default: true
        }
    }

    /// Whether the file may yet be a 3D model: the computer draws them and has not said.
    private var mayBeModel: Bool {
        guard phone.drawsModels, item.kind == "file" else { return false }
        return phone.modelled[item.id] != .notModel
    }

    /// Whether the file is a page typed in as it is laid out: the computer reads pages into
    /// blocks, and did not say this one is none.
    private var typedAsLaidOut: Bool {
        item.kind == "page" && phone.typesPages && phone.typedPages[item.id]?.refused != true
    }

    @ViewBuilder private var fetched: some View {
        switch phone.fetches[item.id] {
        // A file brought again after a change is shown anew.
        case .ready(let url): FileView(item: item, url: url).id(url)
        case .failed:
            ContentUnavailableView("Can't read this file", systemImage: "exclamationmark.triangle")
        case .fetching(let received, let size):
            ProgressView(value: Double(received), total: Double(max(size, received, 1)))
                .padding(40)
        case nil: ProgressView()
        }
    }
}

/// The room a file has: all of the screen but the bar of its tab, or all of it with a way back that
/// floats.
struct Alone: ViewModifier {
    let inTab: Bool

    func body(content: Content) -> some View {
        if inTab { content.modifier(Barless()).overBar() } else { content.headless() }
    }
}

/// A round button of glass on a screen with no bar, as the system's bar has them.
private struct Floating: ViewModifier {
    func body(content: Content) -> some View {
        #if os(iOS)
            if #available(iOS 26, *) {
                content.buttonStyle(.glass).buttonBorderShape(.circle).controlSize(.large)
            } else {
                content.buttonStyle(.bordered).buttonBorderShape(.circle).background(.bar, in: Circle())
            }
        #else
            content
        #endif
    }
}

extension Item {
    /// What its screen is called: a page the person made is not called by its kind of file.
    var title: String { FileScreen.isWebPage(self) ? (name as NSString).deletingPathExtension : name }
}

/// How a kind of file is shown.
private enum Showing {
    case picture, film, page, web, diagram, text, unknown

    /// The kinds the system's web view draws: a drawing in SVG, and a live HTML page.
    private static let webExtensions: Set<String> = ["svg", "html", "htm"]

    /// Plain files this size or smaller are read as text when they are text.
    private static let textMostBytes = 2 * 1024 * 1024

    init(_ item: Item, at url: URL) {
        let fileExtension = (item.fileExtension ?? "").lowercased()
        switch item.kind {
        case _ where Showing.webExtensions.contains(fileExtension): self = .web
        case _ where Mermaid.extensions.contains(fileExtension): self = .diagram
        case "image": self = .picture
        case "video", "audio": self = .film
        case "page": self = .page
        default:
            let small = (item.size ?? 0) <= Showing.textMostBytes
            self = small && (try? String(contentsOf: url, encoding: .utf8)) != nil ? .text : .unknown
        }
    }
}

private struct FileView: View {
    let item: Item
    let url: URL

    var body: some View {
        switch Showing(item, at: url) {
        case .picture: Picture(url: url)
        case .film: Film(url: url)
        case .web: WebPage(url: url)
        case .diagram: DiagramFile(item: item, url: url)
        case .page: PageFile(item: item, url: url)
        case .text: TextFile(item: item, url: url).id(url)
        case .unknown:
            ContentUnavailableView(
                "No view for this kind yet", systemImage: "doc",
                description: Text(item.fileName))
        }
    }
}

/// A picture, fitted to the screen; a pinch looks closer.
struct Picture: View {
    let url: URL
    @State private var zoom = 1.0
    @GestureState private var pinch = 1.0

    var body: some View {
        ScrollView([.horizontal, .vertical]) {
            picture?
                .resizable()
                .scaledToFit()
                .containerRelativeFrame([.horizontal, .vertical]) { length, _ in
                    length * zoom * pinch
                }
        }
        .gesture(
            MagnifyGesture()
                .updating($pinch) { value, pinch, _ in pinch = value.magnification }
                .onEnded { zoom = min(max(zoom * $0.magnification, 1), 8) }
        )
    }

    private var picture: Image? {
        PlatformPicture(contentsOfFile: url.path).map(Image.init(picture:))
    }
}

/// A film or a sound, played by the system's player, when this device's system can play its
/// kind.
private struct Film: View {
    let url: URL
    @State private var player: AVPlayer?
    /// Whether the system can play the file; `nil` until it has looked.
    @State private var playable: Bool?

    var body: some View {
        Group {
            switch playable {
            case true?: VideoPlayer(player: player)
            case false?:
                ContentUnavailableView(
                    "This phone can't play this kind", systemImage: "play.slash",
                    description: Text(url.lastPathComponent))
            case nil: ProgressView()
            }
        }
        .task {
            let can = (try? await AVURLAsset(url: url).load(.isPlayable)) ?? false
            if can { player = AVPlayer(url: url) }
            playable = can
        }
        .onDisappear { player?.pause() }
    }
}

#if canImport(UIKit)
    import WebKit

    /// A drawing in SVG or a live HTML page, drawn by the system's web view from this device's
    /// copy of the file. It reaches nothing but that file.
    private struct WebPage: UIViewRepresentable {
        let url: URL

        func makeUIView(context: Context) -> WKWebView {
            let view = WKWebView()
            view.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
            return view
        }

        func updateUIView(_ view: WKWebView, context: Context) {}
    }
#else
    private struct WebPage: View {
        let url: URL
        var body: some View { PlainText(text: (try? String(contentsOf: url, encoding: .utf8)) ?? "") }
    }
#endif

/// A page (Markdown) of a computer that does not send its blocks: read, not typed in.
private struct PageFile: View {
    let item: Item
    let url: URL

    var body: some View {
        PageText(text: (try? String(contentsOf: url, encoding: .utf8)) ?? "", file: item.id)
    }
}

/// Text as it is written, in the terminal's type.
struct PlainText: View {
    let text: String

    var body: some View {
        ScrollView {
            Text(text)
                .font(.system(.footnote, design: .monospaced))
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
        }
    }
}

/// A page (Markdown) to read: headings, lists, quotes, code, tables and paragraphs, a block a
/// line.
struct PageText: View {
    let text: String
    let file: String

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                ForEach(Array(PageBlock.blocks(of: text).enumerated()), id: \.offset) { _, block in
                    block.view
                }
            }
            .scrollTargetLayout()
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding()
        }
        .modifier(ReadingPlace(key: "text-" + file))
    }
}

/// One block of a page.
enum PageBlock: Equatable {
    case heading(level: Int, String)
    /// A list item, and how many lists deep it is (0 for the outermost).
    case bullet(String, depth: Int)
    /// A numbered item, with its number as written ("2.").
    case numbered(String, String, depth: Int)
    case quote(String)
    case code(String)
    /// A Mermaid diagram's source, its fence closed: one still being written is code.
    case diagram(String)
    case rule
    case paragraph(String)
    /// A table: its rows of cells, the first row its headings.
    case table([[String]])

    /// The page's blocks, top to bottom. Lines of one paragraph join; a fence holds code as
    /// written.
    static func blocks(of text: String) -> [PageBlock] {
        var blocks: [PageBlock] = []
        var paragraph: [String] = []
        var code: [String]?
        var language = ""
        var table: [[String]] = []
        func endParagraph() {
            if !paragraph.isEmpty { blocks.append(.paragraph(paragraph.joined(separator: " "))) }
            paragraph = []
            if !table.isEmpty { blocks.append(.table(table)) }
            table = []
        }
        for line in text.components(separatedBy: "\n") {
            if code == nil, let cells = row(line) {
                if !paragraph.isEmpty { endParagraph() }
                // The line of dashes under the headings draws nothing.
                if !cells.allSatisfy({ !$0.isEmpty && $0.allSatisfy { "-: ".contains($0) } }) {
                    table.append(cells)
                }
            } else if line.trimmingCharacters(in: .whitespaces).hasPrefix("```") {
                endParagraph()
                if let fenced = code?.joined(separator: "\n") {
                    blocks.append(Mermaid.names(language) ? .diagram(fenced) : .code(fenced))
                }
                language = line.trimmingCharacters(in: CharacterSet(charactersIn: " \t`"))
                code = code == nil ? [] : nil
            } else if code != nil {
                code?.append(line)
            } else if let block = single(line) {
                endParagraph()
                blocks.append(block)
            } else if line.trimmingCharacters(in: .whitespaces).isEmpty {
                endParagraph()
            } else {
                if !table.isEmpty { endParagraph() }
                paragraph.append(line.trimmingCharacters(in: .whitespaces))
            }
        }
        endParagraph()
        if let fenced = code { blocks.append(.code(fenced.joined(separator: "\n"))) }
        return blocks
    }

    /// The cells of `line` when it is a row of a table: a line between bars.
    private static func row(_ line: String) -> [String]? {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.hasPrefix("|"), trimmed.hasSuffix("|"), trimmed.count > 1 else { return nil }
        return trimmed.dropFirst().dropLast().components(separatedBy: "|").map {
            $0.trimmingCharacters(in: .whitespaces)
        }
    }

    /// The block `line` is by itself, when it is one.
    private static func single(_ line: String) -> PageBlock? {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        // An item two or more spaces in is in the list above it.
        let depth = min(line.prefix { $0 == " " }.count / 2, 4)
        let marks = trimmed.prefix { $0 == "#" }.count
        if (1...6).contains(marks), trimmed.dropFirst(marks).hasPrefix(" ") {
            return .heading(level: marks, String(trimmed.dropFirst(marks + 1)))
        }
        if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") {
            return .bullet(String(trimmed.dropFirst(2)), depth: depth)
        }
        let digits = trimmed.prefix { $0.isNumber }.count
        if digits > 0, trimmed.dropFirst(digits).hasPrefix(". ") {
            return .numbered(
                String(trimmed.prefix(digits + 1)), String(trimmed.dropFirst(digits + 2)), depth: depth)
        }
        if trimmed.hasPrefix("> ") { return .quote(String(trimmed.dropFirst(2))) }
        if trimmed == "---" || trimmed == "***" { return .rule }
        return nil
    }

    /// Bold, italic, code and links inside a block.
    private static func inline(_ text: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace)
        return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
    }

    /// A list item: its mark, then its text, set in by how deep its list is.
    private static func item(_ mark: String, _ text: String, _ depth: Int) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(mark).monospacedDigit()
            Text(inline(text))
        }
        .padding(.leading, CGFloat(depth) * 18)
    }

    /// A table, each column as wide as its widest cell up to a width a phone shows several
    /// of; one wider than the screen is dragged sideways.
    private static func grid(_ rows: [[String]]) -> some View {
        ScrollView(.horizontal) {
            Grid(alignment: .topLeading, horizontalSpacing: 14, verticalSpacing: 6) {
                ForEach(Array(rows.enumerated()), id: \.offset) { number, cells in
                    GridRow {
                        ForEach(Array(cells.enumerated()), id: \.offset) { _, cell in
                            CellRoom(widest: 200) {
                                Text(inline(cell)).fontWeight(number == 0 ? .semibold : .regular)
                            }
                        }
                    }
                    if number < rows.count - 1 { Divider() }
                }
            }
            .fixedSize()
            .font(.subheadline)
        }
    }

    @ViewBuilder var view: some View {
        switch self {
        case .heading(let level, let text):
            Text(PageBlock.inline(text))
                .font(level == 1 ? .title.bold() : level == 2 ? .title2.bold() : .headline)
                .padding(.top, 6)
        case .bullet(let text, let depth): PageBlock.item("•", text, depth)
        case .numbered(let number, let text, let depth): PageBlock.item(number, text, depth)
        case .quote(let text):
            Text(PageBlock.inline(text)).foregroundStyle(.secondary).padding(.leading, 12)
        case .code(let text): CodeBlockText(text: text)
        case .diagram(let source): DiagramBlock(source: source) { CodeBlockText(text: source) }
        case .rule: Divider()
        case .paragraph(let text): Text(PageBlock.inline(text))
        case .table(let rows): PageBlock.grid(rows)
        }
    }
}
