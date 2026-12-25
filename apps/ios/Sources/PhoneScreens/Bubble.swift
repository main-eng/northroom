import SwiftUI

/// What the person said, on the right.
struct Bubble: View {
    let text: String

    var body: some View {
        Text(text)
            .textSelection(.enabled)
            .padding(.horizontal, 16).padding(.vertical, 11)
            .foregroundStyle(.white)
            .background(Color.accentColor, in: .bubble)
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.leading, 44)
    }
}

extension Shape where Self == RoundedRectangle {
    /// The shape of a message.
    static var bubble: RoundedRectangle { RoundedRectangle(cornerRadius: 22, style: .continuous) }
}

extension ShapeStyle where Self == Color {
    /// What a message that is not the person's is filled with: a step off the background.
    static var bubble: Color {
        #if os(iOS)
            Color(uiColor: .secondarySystemBackground)
        #else
            Color(nsColor: .controlBackgroundColor)
        #endif
    }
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
