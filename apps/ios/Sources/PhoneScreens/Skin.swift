import PhoneLink
import SwiftUI

/// What the phone is drawn in: the computer's theme in the phone's look (ADR-0027), so it looks as
/// Northroom does there. What a computer does not say, as one from before sends only its accent and
/// the colours of a session's states, is the system's.
struct Skin {
    var needsYou: Color = .orange
    var finished: Color = .green
    var working: Color = .blue
    var idle: Color = .gray
    var accent: Color? = nil
    /// The rest of the theme, from a computer that sends it whole.
    var dress: Dress?
    /// The theme's painting, once it is here and made ready.
    var painting: Painting?
    /// Whether the person lets themes move.
    var moves = false

    init() {}

    init(_ look: Look, painting: Painting? = nil, moves: Bool = false) {
        needsYou = Color(hex: look.needsYou) ?? .orange
        finished = Color(hex: look.finished) ?? .green
        working = Color(hex: look.working) ?? .blue
        idle = Color(hex: look.idle) ?? .gray
        accent = Color(hex: look.accent)
        dress = look.dress
        self.painting = painting
        self.moves = moves
    }

    /// The colour of a session's state as the computer names it (`needs-you`, `finished`, …).
    func of(_ state: String) -> Color {
        switch state {
        case "needs-you": needsYou
        case "finished": finished
        case "working": working
        default: idle
        }
    }

    /// The theme's colour called `name`; `nil` without a theme.
    private func named(_ name: String) -> Color? { dress.flatMap { Color(hex: $0.colors[name]) } }

    var text: Color? { named("foreground") }
    var muted: Color? { named("muted-foreground") }
    /// What is written on the accent.
    var onAccent: Color { named("primary-foreground") ?? .white }
    var line: Color? { named("border") }

    /// A step off the ground: a row, a message, a card. Over glass it is a little of the text's
    /// colour, so it is glass too.
    var raised: Color? { named("card") }
    /// A step off that.
    var sunk: Color? { named("muted") }
    /// A card where there is no painting to lay glass over.
    var panel: Color? { named("panel") }

    /// The colour of the ground itself, opaque: over a painting, the glass's tint.
    var ground: Color? { dress.flatMap { Color(hex: $0.colors["ground"]?.prefix(7).description) } }

    /// The face of headings, `size` points large, when the theme brings one.
    @MainActor func heading(_ size: CGFloat) -> Font? {
        dress?.heading.flatMap { Gallery.face(named: $0, size: size) }.map { Font($0) }
    }
}

#if canImport(UIKit)
    /// The theme's colours for words in the system's own text views.
    struct Inks: Equatable {
        var text: UIColor
        var muted: UIColor
        /// What a word of code in a line stands on.
        var fill: UIColor

        init(_ skin: Skin) {
            text = skin.text.map { UIColor($0) } ?? .label
            muted = skin.muted.map { UIColor($0) } ?? .secondaryLabel
            fill = skin.sunk.map { UIColor($0) } ?? .secondarySystemFill
        }
    }
#endif

extension Color {
    /// The colour `#rrggbb` names; `nil` for anything else.
    init?(hex: String) {
        let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        self.init(
            .sRGB,
            red: Double((value >> 16) & 0xFF) / 255,
            green: Double((value >> 8) & 0xFF) / 255,
            blue: Double(value & 0xFF) / 255)
    }
}

private struct SkinKey: EnvironmentKey {
    static let defaultValue = Skin()
}

extension EnvironmentValues {
    var skin: Skin {
        get { self[SkinKey.self] }
        set { self[SkinKey.self] = newValue }
    }
}

/// Puts the computer's theme for the look the phone is in on everything under it. The theme
/// changes whole: its painting is made ready before any of it shows.
struct Skinned: ViewModifier {
    let phone: Phone
    @Environment(\.colorScheme) private var scheme
    @Environment(\.scenePhase) private var phase
    @State private var worn: Skin?
    /// How many times a painting that was not made was to be made again.
    @State private var tries = 0

    /// What the theme is made ready from.
    private struct Wanted: Equatable {
        var look: Look?
        var shader: String?
        var moves: Bool
        /// Its files came.
        var here: Bool
        var tries: Int
    }

    func body(content: Content) -> some View {
        let wanted = wanted
        let skin = worn ?? wanted.look.map { Skin($0) } ?? Skin()
        content
            .environment(\.skin, skin)
            .tint(skin.accent)
            .modifier(Inked(skin: skin))
            .task(id: wanted) {
                guard let look = wanted.look else { return worn = nil }
                let painting = await phone.gallery.painting(look.dress?.picture, shader: wanted.shader)
                guard !Task.isCancelled else { return }
                let next = Skin(look, painting: painting, moves: wanted.moves)
                if worn == nil { worn = next } else { withAnimation(.easeInOut(duration: 0.4)) { worn = next } }
            }
            // The system draws the app in both modes as it leaves the front, where no painting is
            // made.
            .onChange(of: phase == .active && lacksPainting) { _, again in if again { tries += 1 } }
    }

    private var lacksPainting: Bool { worn.map { $0.painting == nil && $0.dress?.picture != nil } ?? false }

    private var wanted: Wanted {
        let look = phone.looks.map { scheme == .dark ? $0.dark : $0.light }
        return Wanted(
            look: look, shader: phone.looks?.shader, moves: phone.looks?.moves ?? false,
            here: phone.gallery.isWhole, tries: tries)
    }
}

/// Writes in the theme's colours: what is first, second and third in weight.
private struct Inked: ViewModifier {
    let skin: Skin

    func body(content: Content) -> some View {
        if let text = skin.text, let muted = skin.muted {
            content
                .foregroundStyle(text, muted, muted.opacity(0.6))
                // With three colours to write in, a symbol would take one for each of its parts.
                .symbolRenderingMode(.monochrome)
        } else {
            content
        }
    }
}
