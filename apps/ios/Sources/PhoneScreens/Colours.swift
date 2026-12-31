import PhoneLink
import SwiftUI

#if canImport(UIKit)
    import UIKit
#endif

/// Code in its colours, as the computer colours it (ADR-0015): a source file, and each code
/// block of a page and of what an agent said. The computer holds the grammars and the themes; it
/// moves each colour until it reads at 4.5:1 on the ground this device says it draws the code
/// on, as it does for its own, and sends both looks at once.
extension Phone {
    /// Whether the computer colours code for this device; one from before sends none.
    public var coloursCode: Bool { can.contains("colours") }

    /// What a page's code blocks are drawn on, asked with its blocks.
    var pageGrounds: Grounds? { coloursCode ? Ground.pageCode.grounds(in: looks) : nil }

    /// What the code blocks of what an agent said are drawn on, asked with its parts.
    var saidGrounds: Grounds? { coloursCode ? Ground.saidCode.grounds(in: looks) : nil }

    /// Asks for the source file `file` in its colours, as the computer has it now.
    public func askColours(of file: String) {
        guard coloursCode else { return }
        send(.colours(file: file, grounds: Ground.screen.grounds(in: looks)))
    }

    /// A file typed in here was saved: its colours are asked for again, of what it holds now.
    func saved(colouredFile file: String) {
        if colouredFiles[file] != nil { askColours(of: file) }
    }
}

/// A source file's colours, once the computer has said.
public enum ColouredFile: Equatable, Sendable {
    /// Its colours, of its text as it was `units` UTF-16 units long.
    case coloured(units: Int, CodeColours)
    /// The computer colours no text of it.
    case plain
}

/// The grounds this device draws code and charts on, each its own, which the computer moves
/// their colours to read on: the theme's, or the system's.
enum Ground: ShapeStyle {
    /// The screen's own: a source file's.
    case screen
    /// A sheet's under its charts, which hides the cells there.
    case chart
    /// A code block of a page, a step off the page's ground.
    case pageCode
    /// A code block of what an agent said, a step off its bubble.
    case saidCode

    func resolve(in environment: EnvironmentValues) -> Color { color(in: environment.skin) }

    func color(in skin: Skin) -> Color {
        guard skin.dress != nil else { return system }
        switch self {
        case .screen: return Color(hex: skin.dress?.worst) ?? system
        case .chart: return skin.ground ?? system
        case .pageCode: return skin.raised ?? system
        case .saidCode: return skin.sunk ?? system
        }
    }

    /// The ground in each of the device's looks: over glass, as it is where the painting makes it
    /// worst for text.
    func grounds(in looks: Looks?) -> Grounds {
        let system = systems
        guard let looks else { return system }
        return Grounds(
            light: looks.light.dress.flatMap(stood) ?? system.light,
            dark: looks.dark.dress.flatMap(stood) ?? system.dark)
    }

    /// The ground and the text's colour on it in each of the device's looks, for a diagram: both
    /// the theme's, or both the system's.
    func papers(in looks: Looks?) -> (light: Paper, dark: Paper) {
        func paper(_ look: Look?, else system: Paper) -> Paper {
            guard let dress = look?.dress, let ground = stood(in: dress), let under = RGBA(ground),
                let ink = dress.colors["foreground"].flatMap(RGBA.init)
            else { return system }
            return Paper(ground: ground, ink: ink.over(under).hex)
        }
        let system = systems
        return (
            paper(looks?.light, else: Paper(ground: system.light, ink: "#000000")),
            paper(looks?.dark, else: Paper(ground: system.dark, ink: "#ffffff"))
        )
    }

    /// The colour it comes to in `dress`: its share of the text's colour over the glass.
    private func stood(in dress: Dress) -> String? {
        if self == .chart { return dress.colors["ground"].flatMap(RGBA.init)?.hex }
        guard let under = dress.worst.flatMap(RGBA.init) else { return nil }
        let over: [RGBA?] =
            switch self {
            case .screen, .chart: []
            case .pageCode: [dress.colors["card"].flatMap(RGBA.init)]
            case .saidCode: ["card", "muted"].map { dress.colors[$0].flatMap(RGBA.init) }
            }
        return over.compactMap { $0 }.reduce(under) { $1.over($0) }.hex
    }

    #if canImport(UIKit)
        private var uiColor: UIColor {
            switch self {
            case .screen, .chart: .systemBackground
            case .pageCode: .secondarySystemBackground
            case .saidCode: .tertiarySystemBackground
            }
        }

        private var system: Color { Color(uiColor: uiColor) }

        private var systems: Grounds { Grounds(light: hex(of: .light), dark: hex(of: .dark)) }

        private func hex(of style: UIUserInterfaceStyle) -> String {
            let resolved = uiColor.resolvedColor(with: UITraitCollection(userInterfaceStyle: style))
            var (red, green, blue, alpha): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
            resolved.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            let byte = { (channel: CGFloat) in Int((min(max(channel, 0), 1) * 255).rounded()) }
            return String(format: "#%02x%02x%02x", byte(red), byte(green), byte(blue))
        }
    #else
        /// Off a phone, the system's grounds as a phone has them.
        private var systems: Grounds {
            switch self {
            case .screen, .chart: Grounds(light: "#ffffff", dark: "#000000")
            case .pageCode: Grounds(light: "#f2f2f7", dark: "#1c1c1e")
            case .saidCode: Grounds(light: "#ffffff", dark: "#2c2c2e")
            }
        }

        private var system: Color { Color(hex: systems.light) ?? .clear }
    #endif
}

extension Dress {
    /// The colour text reads worst on: the glass where the painting makes it so, or the ground.
    var worst: String? { picture?.worst ?? colors["ground"] }
}

/// A colour of a theme, from `#rrggbb` or `#rrggbbaa`, each part 0 to 255 and how opaque it is.
struct RGBA: Equatable {
    var parts: [Double]
    var alpha: Double

    init?(_ hex: String) {
        let digits = hex.dropFirst()
        guard hex.hasPrefix("#"), [6, 8].contains(digits.count), let value = UInt32(digits, radix: 16)
        else { return nil }
        let whole = digits.count == 6 ? UInt64(value) << 8 | 0xff : UInt64(value)
        parts = [24, 16, 8].map { Double(whole >> $0 & 0xff) }
        alpha = Double(whole & 0xff) / 255
    }

    /// This laid over an opaque `under`.
    func over(_ under: RGBA) -> RGBA {
        var laid = under
        laid.parts = zip(parts, under.parts).map { $0 * alpha + $1 * (1 - alpha) }
        return laid
    }

    var hex: String {
        let bytes = parts.map { Int($0.rounded()) }
        return String(format: "#%02x%02x%02x", bytes[0], bytes[1], bytes[2])
    }
}

/// Code's text in its colours, set as the computer sets it: bold, underlined or struck through
/// where the theme says, never slanted.
enum CodeInk {
    /// `text` with `spans` over it, in `font` and its bold, for a view of words.
    static func attributed(_ text: String, spans: [InkSpan], font: Font) -> AttributedString {
        var attributed = AttributedString(text)
        attributed.font = font
        for span in spans {
            guard let range = range(of: span, in: text, within: attributed) else { continue }
            if let ink = span.ink, let colour = Color(hex: ink) {
                attributed[range].foregroundColor = colour
            }
            if span.bold { attributed[range].font = font.bold() }
            if span.underlined { attributed[range].underlineStyle = .single }
            if span.struck { attributed[range].strikethroughStyle = .single }
        }
        return attributed
    }

    private static func range(
        of span: InkSpan, in text: String, within attributed: AttributedString
    )
        -> Range<AttributedString.Index>?
    {
        let units = text.utf16
        guard span.length > 0, span.from >= 0, span.from + span.length <= units.count,
            let start = units.index(
                units.startIndex, offsetBy: span.from, limitedBy: units.endIndex
            )
            .flatMap({ $0.samePosition(in: text) }),
            let end = units.index(start, offsetBy: span.length, limitedBy: units.endIndex)?
                .samePosition(in: text),
            let from = AttributedString.Index(start, within: attributed),
            let to = AttributedString.Index(end, within: attributed)
        else { return nil }
        return from..<to
    }

    #if canImport(UIKit)
        /// Sets `spans` over `text`: the text's own colour where no span names one.
        static func apply(
            _ spans: [InkSpan], to text: NSMutableAttributedString,
            fonts: (plain: UIFont, bold: UIFont), ink: UIColor
        ) {
            let whole = NSRange(location: 0, length: text.length)
            text.beginEditing()
            text.addAttribute(.foregroundColor, value: ink, range: whole)
            text.addAttribute(.font, value: fonts.plain, range: whole)
            text.removeAttribute(.underlineStyle, range: whole)
            text.removeAttribute(.strikethroughStyle, range: whole)
            for span in spans {
                let range = NSRange(location: span.from, length: span.length)
                guard range.length > 0, NSMaxRange(range) <= text.length else { continue }
                if let hex = span.ink, let colour = UIColor(hex: hex) {
                    text.addAttribute(.foregroundColor, value: colour, range: range)
                }
                if span.bold { text.addAttribute(.font, value: fonts.bold, range: range) }
                if span.underlined {
                    text.addAttribute(
                        .underlineStyle, value: NSUnderlineStyle.single.rawValue, range: range)
                }
                if span.struck {
                    text.addAttribute(
                        .strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: range)
                }
            }
            text.endEditing()
        }
    #endif
}

#if canImport(UIKit)
    extension UIColor {
        /// The colour `#rrggbb` names; `nil` for anything else.
        convenience init?(hex: String) {
            let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
            guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
            self.init(
                red: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255,
                blue: CGFloat(value & 0xFF) / 255, alpha: 1)
        }
    }
#endif

/// The code blocks of what an agent said, in their colours, by their source; empty elsewhere.
private struct SaidCodeKey: EnvironmentKey {
    static let defaultValue: [String: CodeColours] = [:]
}

/// What the code blocks under it are drawn on.
private struct CodeGroundKey: EnvironmentKey {
    static let defaultValue = Ground.pageCode
}

extension EnvironmentValues {
    var saidCode: [String: CodeColours] {
        get { self[SaidCodeKey.self] }
        set { self[SaidCodeKey.self] = newValue }
    }

    var codeGround: Ground {
        get { self[CodeGroundKey.self] }
        set { self[CodeGroundKey.self] = newValue }
    }
}

/// A code block of a page read here or of what an agent said: its source as written, dragged
/// sideways when it is wider than the screen, in its colours where the computer sent them.
struct CodeBlockText: View {
    let text: String
    /// Where the block is drawn: in a bubble, or on a page.
    @Environment(\.codeGround) private var ground
    @Environment(\.saidCode) private var saidCode
    @Environment(\.colorScheme) private var scheme

    private static let font = Font.system(.footnote, design: .monospaced)

    var body: some View {
        ScrollView(.horizontal) {
            Text(shown).padding(10)
        }
        .background(ground, in: RoundedRectangle(cornerRadius: 6))
    }

    private var shown: AttributedString {
        let spans = saidCode[text]?.inked(dark: scheme == .dark).spans ?? []
        return CodeInk.attributed(text, spans: spans, font: CodeBlockText.font)
    }
}
