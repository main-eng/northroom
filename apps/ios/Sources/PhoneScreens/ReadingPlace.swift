import SwiftUI

/// View state lives only for the paired computer. Remember a visible page,
/// block or row rather than pixels so the place survives a different width.
struct ReadingPlace: ViewModifier {
    let key: String
    @Environment(Phone.self) private var phone
    @State private var visible: Int?

    func body(content: Content) -> some View {
        content
            .scrollPosition(id: $visible, anchor: .top)
            .onAppear { visible = phone.readingPlaces[key] }
            .onDisappear {
                if let visible { phone.readingPlaces[key] = visible }
            }
    }
}
