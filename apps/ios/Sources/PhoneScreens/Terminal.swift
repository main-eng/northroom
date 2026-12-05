import CoreText
import PhoneLink
import SwiftUI

/// One session: its terminal, filling the screen, over a bar to write it a message. The bar's
/// keyboard button swaps it for the keys a terminal takes one at a time. A drag moves through
/// earlier output.
struct SessionScreen: View {
    let session: String
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    /// The keyboard types straight into the terminal, a key at a time.
    @State private var typing = false
    /// The keys row shows in place of the message bar.
    @State private var raw = false
    @State private var message = ""
    @FocusState private var writing: Bool
    /// The lines the finger's drag has scrolled so far.
    @State private var linesDragged = 0

    var body: some View {
        VStack(spacing: 0) {
            GeometryReader { space in
                let grid = Cell.grid(in: space.size)
                ZStack(alignment: .topLeading) {
                    ground
                    if let screen = phone.screen { TerminalText(screen: screen) }
                    if phone.state != .connected {
                        Reaching().frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(.regularMaterial)
                    }
                    #if canImport(UIKit)
                        KeyCatcher(
                            active: $typing, typed: { phone.typed($0) }, erased: { phone.erased() }
                        )
                        .frame(width: 0, height: 0)
                    #endif
                }
                .clipped()
                .contentShape(Rectangle())
                .onTapGesture { if raw { typing.toggle() } else { writing.toggle() } }
                .gesture(scrolling)
                .accessibilityElement()
                .accessibilityIdentifier("Terminal")
                // Waits out the keyboard's slide, then asks for the grid that fits.
                .task(id: grid) {
                    try? await Task.sleep(for: .milliseconds(200))
                    guard !Task.isCancelled else { return }
                    await phone.watch(session: session, columns: grid.columns, lines: grid.lines)
                }
            }
            // Keeps the text off the screen's edges.
            .padding(.horizontal, 6)
            if asks { answers }
            if raw { keys } else { bar }
        }
        .background(ground.ignoresSafeArea())
        #if os(iOS)
            .toolbar(.hidden, for: .navigationBar, .tabBar)
        #endif
        .onDisappear { Task { await phone.leave() } }
        .onChange(of: phone.gone) { _, gone in if gone { dismiss() } }
    }

    private var ground: Color { Color(hex: phone.screen?.ground) ?? .black }

    /// Dragging moves through earlier output a line at a time, as the finger crosses each one.
    private var scrolling: some Gesture {
        DragGesture(minimumDistance: Cell.size.height)
            .onChanged { drag in
                let lines = Int(drag.translation.height / Cell.size.height)
                let step = lines - linesDragged
                guard step != 0 else { return }
                linesDragged = lines
                Task { await phone.scroll(lines: step) }
            }
            .onEnded { _ in linesDragged = 0 }
    }

    /// Whether the session is waiting on the person.
    private var asks: Bool {
        phone.sessions.first { $0.id == session }?.activity == .needsYou
    }

    /// Whether an agent runs in the session, which is written to in sentences.
    private var agentRuns: Bool {
        phone.sessions.first { $0.id == session }?.agent.isEmpty == false
    }

    /// One-tap answers to what an agent asks: Enter takes the choice it offers, Escape turns it
    /// down.
    private var answers: some View {
        HStack(spacing: 12) {
            Button("Yes") { Task { await phone.press(.enter) } }
                .buttonStyle(.borderedProminent).frame(maxWidth: .infinity)
            Button("No") { Task { await phone.press(.escape) } }
                .buttonStyle(.bordered).frame(maxWidth: .infinity)
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
        .background(.bar)
    }

    /// The way back, a message to write, and the way to the terminal's own keys.
    private var bar: some View {
        HStack(spacing: 4) {
            key(symbol: "chevron.left", named: "Back") { dismiss() }.frame(width: 40)
            TextField(agentRuns ? "Message" : "Command", text: $message)
                .focused($writing)
                .submitLabel(.send)
                .onSubmit(sendMessage)
                .autocorrectionDisabled(!agentRuns)
                #if os(iOS)
                    .textInputAutocapitalization(agentRuns ? .sentences : .never)
                #endif
                .padding(.horizontal, 12).padding(.vertical, 8)
                .background(.quaternary, in: Capsule())
                .accessibilityIdentifier("Message")
            key(symbol: "keyboard", named: "Terminal Keys") {
                writing = false
                raw = true
                typing = true
            }
            .frame(width: 40)
        }
        .padding(.trailing, 4)
        .background(.bar)
    }

    private func sendMessage() {
        // An empty message is a bare Enter, which a prompt may be waiting for.
        if message.isEmpty {
            Task { await phone.press(.enter) }
        } else {
            phone.say(message)
            message = ""
        }
        writing = true
    }

    /// The keys a phone's keyboard lacks, for a terminal typed into a key at a time.
    private var keys: some View {
        HStack(spacing: 0) {
            key(symbol: "chevron.left", named: "Back") { dismiss() }
            key("esc", .escape)
            key("tab", .tab)
            key(symbol: "arrow.left", .left)
            key(symbol: "arrow.up", .up)
            key(symbol: "arrow.down", .down)
            key(symbol: "arrow.right", .right)
            key("stop", .interrupt).tint(.red)
            key(symbol: "text.bubble", named: "Message") {
                typing = false
                raw = false
            }
        }
        .font(.callout)
        .background(.bar)
    }

    private func key(_ name: String, _ pressed: PressedKey) -> some View {
        Button(name) { Task { await phone.press(pressed) } }
            .frame(maxWidth: .infinity, minHeight: 40)
    }

    private func key(symbol: String, _ pressed: PressedKey) -> some View {
        key(symbol: symbol, named: pressed.rawValue) { Task { await phone.press(pressed) } }
    }

    private func key(symbol: String, named name: String, _ action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            Image(systemName: symbol).frame(maxWidth: .infinity, minHeight: 40)
        }
        .accessibilityLabel(name)
    }
}

#if canImport(UIKit)
    import UIKit

    /// Takes the keyboard for the terminal: what is typed goes out a key at a time, with no
    /// text field in between.
    private struct KeyCatcher: UIViewRepresentable {
        @Binding var active: Bool
        let typed: (String) -> Void
        let erased: () -> Void

        func makeUIView(context: Context) -> Keys { Keys() }

        func updateUIView(_ keys: Keys, context: Context) {
            keys.typed = typed
            keys.erased = erased
            keys.keyboardTaken = { active = $0 }
            guard active != keys.isFirstResponder else { return }
            // After this update, when the view is in its window.
            DispatchQueue.main.async {
                if active { keys.becomeFirstResponder() } else { keys.resignFirstResponder() }
            }
        }
    }

    private final class Keys: UIView, UIKeyInput {
        var typed: (String) -> Void = { _ in }
        var erased: () -> Void = {}
        var keyboardTaken: (Bool) -> Void = { _ in }

        // A terminal takes what is typed as it is.
        var autocorrectionType = UITextAutocorrectionType.no
        var autocapitalizationType = UITextAutocapitalizationType.none
        var spellCheckingType = UITextSpellCheckingType.no
        var smartQuotesType = UITextSmartQuotesType.no
        var smartDashesType = UITextSmartDashesType.no
        var smartInsertDeleteType = UITextSmartInsertDeleteType.no

        override var canBecomeFirstResponder: Bool { true }
        var hasText: Bool { true }
        func insertText(_ text: String) { typed(text) }
        func deleteBackward() { erased() }

        override func becomeFirstResponder() -> Bool {
            let became = super.becomeFirstResponder()
            if became { keyboardTaken(true) }
            return became
        }

        override func resignFirstResponder() -> Bool {
            let resigned = super.resignFirstResponder()
            if resigned { keyboardTaken(false) }
            return resigned
        }
    }

    /// The edge swipe goes back from a screen whose navigation bar is hidden, as the terminal's is.
    extension UINavigationController: @retroactive UIGestureRecognizerDelegate {
        override open func viewDidLoad() {
            super.viewDidLoad()
            interactivePopGestureRecognizer?.delegate = self
        }

        public func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            viewControllers.count > 1
        }
    }
#endif

/// The size of one character of the terminal's type.
enum Cell {
    static let fontName = "Menlo"
    static let fontSize: CGFloat = 12
    static let size: CGSize = {
        let font = CTFontCreateWithName(fontName as CFString, fontSize, nil)
        var letter: UniChar = 77
        var glyph = CGGlyph()
        CTFontGetGlyphsForCharacters(font, &letter, &glyph, 1)
        let width = CTFontGetAdvancesForGlyphs(font, .horizontal, &glyph, nil, 1)
        let height = CTFontGetAscent(font) + CTFontGetDescent(font) + CTFontGetLeading(font)
        return CGSize(width: width, height: height.rounded(.up))
    }()

    struct Grid: Equatable {
        var columns: Int
        var lines: Int
    }

    /// The whole characters that fit in `space`.
    static func grid(in space: CGSize) -> Grid {
        Grid(columns: Int(space.width / size.width), lines: Int(space.height / size.height))
    }
}

/// A terminal's screen, drawn as rows of text.
struct TerminalText: View {
    let screen: PhoneLink.Screen

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(screen.rows.enumerated()), id: \.offset) { _, runs in
                Text(line(runs))
                    .lineLimit(1)
                    .fixedSize()
                    .frame(height: Cell.size.height, alignment: .leading)
            }
        }
        .font(.custom(Cell.fontName, fixedSize: Cell.fontSize))
        .foregroundStyle(Color(hex: screen.ink) ?? .white)
        .overlay(alignment: .topLeading) { cursor }
    }

    @ViewBuilder private var cursor: some View {
        if let at = screen.cursor, at.count == 2 {
            Rectangle()
                .fill((Color(hex: screen.ink) ?? .white).opacity(0.5))
                .frame(width: Cell.size.width, height: Cell.size.height)
                .offset(x: CGFloat(at[1]) * Cell.size.width, y: CGFloat(at[0]) * Cell.size.height)
        }
    }

    /// One row: each run in its look, at its column.
    private func line(_ runs: [Run]) -> AttributedString {
        var line = AttributedString()
        var column = 0
        for run in runs {
            if run.column > column {
                line += AttributedString(String(repeating: " ", count: run.column - column))
            }
            line += styled(run)
            column = max(column, run.column) + run.text.count
        }
        return line
    }

    private func styled(_ run: Run) -> AttributedString {
        var text = AttributedString(run.text)
        var ink = Color(hex: run.ink)
        if run.dim == true { ink = (ink ?? Color(hex: screen.ink) ?? .white).opacity(0.6) }
        if let ink { text.foregroundColor = ink }
        if let ground = Color(hex: run.ground) { text.backgroundColor = ground }
        var font = Font.custom(Cell.fontName, fixedSize: Cell.fontSize)
        if run.bold == true { font = font.bold() }
        if run.italic == true { font = font.italic() }
        text.font = font
        if run.underline == true { text.underlineStyle = .single }
        if run.strikeout == true { text.strikethroughStyle = .single }
        return text
    }
}

extension Color {
    /// A colour from `#rrggbb` or `#rrggbbaa`.
    init?(hex: String?) {
        guard let hex, hex.hasPrefix("#"), [7, 9].contains(hex.utf8.count),
            var value = UInt32(hex.dropFirst(), radix: 16)
        else { return nil }
        if hex.utf8.count == 7 { value = value << 8 | 0xff }
        self.init(
            red: Double(value >> 24 & 0xff) / 255, green: Double(value >> 16 & 0xff) / 255,
            blue: Double(value >> 8 & 0xff) / 255, opacity: Double(value & 0xff) / 255)
    }
}
