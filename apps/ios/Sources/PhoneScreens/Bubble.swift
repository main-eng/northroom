import SwiftUI

/// What the person said, on the right.
struct Bubble: View {
    let text: String
    @Environment(\.skin) private var skin

    var body: some View {
        Text(text)
            .textSelection(.enabled)
            .padding(.horizontal, 16).padding(.vertical, 11)
            .foregroundStyle(skin.onAccent)
            .background(skin.accent ?? .accentColor, in: .bubble)
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.leading, 44)
    }
}

extension Shape where Self == RoundedRectangle {
    /// The shape of a message.
    static var bubble: RoundedRectangle { RoundedRectangle(cornerRadius: 22, style: .continuous) }
}

extension View {
    /// Glass in a shape where the system has it, and its material where it does not.
    @ViewBuilder func glass(in shape: some Shape) -> some View {
        if #available(iOS 26.0, macOS 26.0, *) {
            glassEffect(.regular, in: shape)
        } else {
            background(.regularMaterial, in: shape)
        }
    }
}
