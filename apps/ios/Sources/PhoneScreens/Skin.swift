import PhoneLink
import SwiftUI

/// The colours a session's states and the accent are drawn in: the computer's skin (ADR-0027),
/// so the phone's sessions look as the computer's do, or the system's from a computer that does
/// not say.
struct Skin {
    var needsYou: Color = .orange
    var finished: Color = .green
    var working: Color = .blue
    var idle: Color = .gray
    var accent: Color? = nil

    init() {}

    init(_ look: Look) {
        needsYou = Color(hex: look.needsYou) ?? .orange
        finished = Color(hex: look.finished) ?? .green
        working = Color(hex: look.working) ?? .blue
        idle = Color(hex: look.idle) ?? .gray
        accent = Color(hex: look.accent)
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
}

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

/// Puts the computer's skin for the look the phone is in on everything under it, and tints it in
/// the skin's accent.
struct Skinned: ViewModifier {
    let looks: (light: Look, dark: Look)?
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        let look = looks.map { scheme == .dark ? $0.dark : $0.light }
        let skin = look.map(Skin.init) ?? Skin()
        content.environment(\.skin, skin).tint(skin.accent)
    }
}
