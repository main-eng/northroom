import CoreText
import PhoneLink
import SwiftUI

/// One session's terminal under the system's navigation bar, over a field to write it a
/// message. The keys a phone's keyboard lacks are in the bar's menu. A drag moves through
/// earlier output.
struct TerminalScreen: View {
    let session: String
    /// Shows what was said in the session in the terminal's place, when that can be read.
    var conversation: (() -> Void)?
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss
    /// The keyboard types straight into the terminal, a key at a time, in place of the field.
    @State private var direct = false
    /// The keyboard is up for typing straight in.
    @State private var typing = false
    @State private var message = ""
    @FocusState private var writing: Bool
    /// The lines the finger's drag has scrolled so far.
    @State private var linesDragged = 0

    var body: some View {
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
            .onTapGesture { if direct { typing.toggle() } else { writing.toggle() } }
            .gesture(scrolling)
            .accessibilityElement()
            .accessibilityIdentifier("Terminal")
            // Waits out the keyboard's slide, then asks for the grid that fits.
            .task(id: grid) {
                try? await Task.sleep(for: .milliseconds(200))
                // A space too small for a terminal, as while the keyboard slides, is not asked for.
                guard !Task.isCancelled, grid.columns >= 20, grid.lines >= 5 else { return }
                await phone.watch(session: session, columns: grid.columns, lines: grid.lines)
            }
        }
        // Keeps the text off the screen's edges.
        .padding(.horizontal, 6)
        .background(ground.ignoresSafeArea())
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 8) {
                if running?.answersWithKeys == true { answers }
                if !direct { field }
            }
            .padding(.horizontal, 12).padding(.vertical, 8)
        }
        .navigationTitle(running?.name ?? "")
        #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.hidden, for: .tabBar)
        #endif
        .toolbar {
            if let conversation {
                Button("Conversation", systemImage: "text.bubble", action: conversation)
            }
            Menu { keys } label: { Label("Keys", systemImage: "keyboard") }
        }
        // The bar, the field and the status bar dress for the terminal's ground, not the phone's.
        #if os(iOS)
            .toolbarColorScheme(dark ? .dark : .light, for: .navigationBar)
        #endif
        .environment(\.colorScheme, dark ? .dark : .light)
        .onDisappear { Task { await phone.leave() } }
        .onChange(of: phone.gone) { _, gone in if gone { dismiss() } }
    }

    private var ground: Color { Color(hex: phone.screen?.ground) ?? .black }

    /// Whether the terminal's ground is dark; a terminal that has not said is black.
    private var dark: Bool {
        guard let hex = phone.screen?.ground, hex.hasPrefix("#"),
            let value = UInt32(hex.dropFirst().prefix(6), radix: 16)
        else { return true }
        let red = Double(value >> 16 & 0xff), green = Double(value >> 8 & 0xff)
        let blue = Double(value & 0xff)
        return 0.299 * red + 0.587 * green + 0.114 * blue < 128
    }

    private var running: Session? { phone.sessions.first { $0.id == session } }

    /// Whether an agent runs in the session, which is written to in sentences.
    private var agentRuns: Bool { running?.agent.isEmpty == false }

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

    /// One-tap answers to what an agent asks: Enter takes the choice it offers, Escape turns it
    /// down.
    private var answers: some View {
        HStack(spacing: 12) {
            Button { Task { await phone.press(.enter) } } label: {
                Text("Enter").frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            Button { Task { await phone.press(.escape) } } label: {
                Text("Escape").frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
        }
        .controlSize(.large)
    }

    /// Whether a program in the session waits for a password, which is typed out of sight.
    private var asksPassword: Bool { running?.asksPassword == true }

    /// A message to write, or a password, and the button that sends it.
    private var field: some View {
        HStack(spacing: 8) {
            Group {
                if asksPassword {
                    SecureField("Password", text: $message)
                } else {
                    TextField(agentRuns ? "Message" : "Command", text: $message)
                }
            }
            .focused($writing)
            .submitLabel(.send)
            .onSubmit(sendMessage)
            .autocorrectionDisabled(!agentRuns)
            #if os(iOS)
                .textInputAutocapitalization(agentRuns ? .sentences : .never)
            #endif
            .padding(.horizontal, 14).padding(.vertical, 9)
            .background(.regularMaterial, in: Capsule())
            .accessibilityIdentifier("Message")
            Button(action: sendMessage) {
                Image(systemName: "arrow.up.circle.fill").font(.title)
            }
            .accessibilityLabel("Send")
        }
    }

    private func sendMessage() {
        if asksPassword {
            // Typed key by key as the person would type it, never pasted, and an empty one
            // is not sent.
            guard !message.isEmpty else { return }
            phone.typed(message)
            phone.typed("\n")
            message = ""
        } else if message.isEmpty {
            // An empty message is a bare Enter, which a prompt may be waiting for.
            Task { await phone.press(.enter) }
        } else {
            phone.say(message)
            message = ""
        }
        writing = true
    }

    /// The keys a phone's keyboard lacks, and typing straight into the terminal.
    @ViewBuilder private var keys: some View {
        key("Escape", "escape", .escape)
        key("Tab", "arrow.right.to.line", .tab)
        ControlGroup {
            key("Left", "arrow.left", .left)
            key("Up", "arrow.up", .up)
            key("Down", "arrow.down", .down)
            key("Right", "arrow.right", .right)
        }
        .controlGroupStyle(.compactMenu)
        Button("Stop", systemImage: "stop.circle", role: .destructive) {
            Task { await phone.press(.interrupt) }
        }
        Divider()
        Toggle("Type Straight In", systemImage: "character.cursor.ibeam", isOn: $direct)
            .onChange(of: direct) { _, direct in
                writing = false
                typing = direct
            }
    }

    private func key(_ name: String, _ symbol: String, _ pressed: PressedKey) -> some View {
        Button(name, systemImage: symbol) { Task { await phone.press(pressed) } }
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
            DispatchQueue.main.async { [weak keys] in
                guard let keys, keys.window != nil, active != keys.isFirstResponder else { return }
                let changed = active ? keys.becomeFirstResponder() : keys.resignFirstResponder()
                if !changed { active = keys.isFirstResponder }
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
