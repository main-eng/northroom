import PhoneLink
import SwiftUI

/// What the person asked: the pictures they sent over their words, as the computer sets them. A
/// tap shows one large.
struct AskedView: View {
    let part: Part
    @State private var opened: Opened?

    private struct Opened: Identifiable {
        let picture: SentPicture
        var id: String { picture.file }
    }

    var body: some View {
        let words = part.words ?? part.text ?? ""
        VStack(alignment: .trailing, spacing: SentSizes.apart) {
            ForEach(Array(SentSizes.rows(of: part.pictures ?? []).enumerated()), id: \.offset) { _, row in
                HStack(alignment: .bottom, spacing: SentSizes.apart) {
                    ForEach(Array(row.enumerated()), id: \.offset) { _, one in
                        SmallPicture(picture: one.picture, size: one.size) { opened = Opened(picture: one.picture) }
                    }
                }
            }
            if !words.isEmpty { Bubble(text: words) }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .sheet(item: $opened) { LargePicture(picture: $0.picture).givesWay() }
    }
}

/// How large the pictures the person sent are drawn over their words: whole, never enlarged, in
/// rows of one height. The computer's are the same (`layout::sent`), but for one alone, which has
/// a phone's width.
enum SentSizes {
    /// How wide and how tall one alone is at most, and each of several.
    static let alone = CGSize(width: 240, height: 200)
    static let each = CGSize(width: 240, height: 120)
    /// The least a side of a long one is: a whole page's screenshot shows its middle, not a sliver.
    static let least: CGFloat = 48
    /// The widest a row is, which has room on the narrowest phone.
    static let widest: CGFloat = 280
    /// The room between two, and over the words.
    static let apart: CGFloat = 8

    static func fitted(_ picture: SentPicture, in most: CGSize) -> CGSize {
        let (wide, tall) = (CGFloat(max(picture.width, 1)), CGFloat(max(picture.height, 1)))
        let scale = min(1, most.width / wide, most.height / tall)
        func side(_ length: CGFloat, _ most: CGFloat) -> CGFloat { min(max(length * scale, min(least, length)), most) }
        return CGSize(width: side(wide, most.width), height: side(tall, most.height))
    }

    static func rows(of pictures: [SentPicture]) -> [[(picture: SentPicture, size: CGSize)]] {
        var rows: [[(picture: SentPicture, size: CGSize)]] = []
        var taken: CGFloat = 0
        for picture in pictures {
            let size = fitted(picture, in: pictures.count == 1 ? alone : each)
            if !rows.isEmpty, taken + apart + size.width <= widest {
                taken += apart + size.width
                rows[rows.count - 1].append((picture, size))
            } else {
                taken = size.width
                rows.append([(picture, size)])
            }
        }
        return rows
    }
}

/// One of them in its place, which it has before it is here.
private struct SmallPicture: View {
    let picture: SentPicture
    let size: CGSize
    let open: () -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        Button(action: open) {
            ZStack {
                Rectangle().fill(.quaternary)
                if let small = phone.small(picture) {
                    Image(picture: small).resizable().scaledToFill()
                }
            }
            .frame(width: size.width, height: size.height)
            .clipShape(shape)
            // A screenshot is often as white, or as dark, as what it stands on.
            .overlay(shape.strokeBorder(.primary.opacity(0.12)))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Picture " + picture.name)
        .onAppear { phone.askSmall(picture) }
    }
}

/// One of them as large as the screen: the small one at once, and the whole file once it is here.
private struct LargePicture: View {
    let picture: SentPicture
    @Environment(Phone.self) private var phone
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if case .ready(let url) = phone.fetches[picture.file] {
                    Picture(url: url)
                } else if let small = phone.small(picture) {
                    Image(picture: small).resizable().scaledToFit()
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .onGround()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
        }
        .task {
            phone.fetch(Item(id: picture.file, name: picture.name, kind: "image", size: nil))
        }
        .onDisappear { phone.discard(picture.file) }
    }
}

extension Phone {
    /// The number a computer gives a picture file's own picture, small.
    private static let itself = 0

    /// `picture` small, once it is here.
    func small(_ picture: SentPicture) -> PlatformPicture? {
        pictures[PictureKey(file: picture.file, picture: Phone.itself)]
    }

    func askSmall(_ picture: SentPicture) { askPicture(Phone.itself, of: picture.file) }
}
