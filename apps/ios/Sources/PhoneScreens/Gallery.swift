import CoreText
import CryptoKit
import PhoneLink
import SwiftUI

/// The files of the computer's theme on this phone: its paintings, their depths, the shader that
/// moves them and its heading face. Each is named by what it holds, so one that is here is never
/// asked for again, and one that came damaged is not kept.
@Observable
@MainActor
public final class Gallery {
    /// Whether all the last look names is here, or will not come.
    private(set) var isWhole = true
    /// What to ask for, in its order.
    @ObservationIgnored private var wanted: [String] = []
    /// What has come of the first of them.
    @ObservationIgnored private var coming = Data()
    @ObservationIgnored private var made: Painting?

    /// The bytes one `art` asks for.
    private static let piece = 512 * 1024
    /// How much is kept of themes that are no longer in use.
    nonisolated private static let keptMost = 64 * 1024 * 1024

    nonisolated private static let folder: URL = {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        return caches.appending(path: "art", directoryHint: .isDirectory)
    }()

    /// Where the file `name` is, or would be. A name the computer made is a digest's digits.
    nonisolated static func file(_ name: String) -> URL? {
        guard !name.isEmpty, name.allSatisfy(\.isHexDigit) else { return nil }
        return folder.appending(path: name)
    }

    nonisolated private static func isHere(_ name: String) -> Bool {
        file(name).map { FileManager.default.fileExists(atPath: $0.path) } ?? false
    }

    /// Starts bringing what of `names` is not here. Returns the first thing to ask, if any.
    func want(_ names: [String]) -> Ask? {
        coming = Data()
        wanted = names.filter { Gallery.file($0) != nil && !Gallery.isHere($0) }
        isWhole = wanted.isEmpty
        if isWhole { Gallery.tidy(keeping: names) }
        return next()
    }

    private func next() -> Ask? {
        wanted.first.map { .art(name: $0, from: coming.count, length: Gallery.piece) }
    }

    /// Takes a piece of `name`. Returns what to ask next, if anything.
    func took(_ name: String, from: Int, size: Int, _ piece: Data) -> Ask? {
        guard name == wanted.first, from == coming.count else { return nil }
        coming.append(piece)
        guard piece.isEmpty || coming.count >= size else { return next() }
        if Gallery.name(of: coming) == name, let file = Gallery.file(name) {
            try? FileManager.default.createDirectory(at: Gallery.folder, withIntermediateDirectories: true)
            try? coming.write(to: file, options: .atomic)
        }
        return after()
    }

    /// The computer has no `name` any more: the theme shows without it.
    func lacks(_ name: String) -> Ask? { name == wanted.first ? after() : nil }

    private func after() -> Ask? {
        coming = Data()
        wanted.removeFirst()
        if wanted.isEmpty { isWhole = true }
        return next()
    }

    nonisolated static func name(of bytes: Data) -> String {
        String(SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined().prefix(32))
    }

    /// Lets go of the oldest files of other themes once they are many.
    nonisolated private static func tidy(keeping names: [String]) {
        let keys: Set<URLResourceKey> = [.contentModificationDateKey, .fileSizeKey]
        let files =
            (try? FileManager.default.contentsOfDirectory(
                at: folder, includingPropertiesForKeys: Array(keys))) ?? []
        let known = files.compactMap { file -> (file: URL, size: Int, date: Date)? in
            guard let of = try? file.resourceValues(forKeys: keys) else { return nil }
            return (file, of.fileSize ?? 0, of.contentModificationDate ?? .distantPast)
        }
        var all = known.map(\.size).reduce(0, +)
        for (file, size, _) in known.sorted(by: { $0.date < $1.date }) where all > keptMost {
            guard !names.contains(file.lastPathComponent) else { continue }
            try? FileManager.default.removeItem(at: file)
            all -= size
        }
    }

    /// Waits for nothing more from the computer that was asked. What came stays: the person's
    /// computers look alike, so the next one mostly wants the same.
    func stop() {
        wanted = []
        coming = Data()
        isWhole = true
    }

    /// Lets go of everything, with the computer it came from.
    func empty() {
        stop()
        made = nil
        try? FileManager.default.removeItem(at: Gallery.folder)
    }

    // MARK: What is made of them

    /// `pictured` ready to draw, once its files are here; `nil` when it cannot be drawn, as nothing
    /// can while the app is behind others.
    func painting(_ pictured: Pictured?, shader: String?) async -> Painting? {
        guard let pictured, let shader else {
            made = nil
            return nil
        }
        if let made, made.pictured == pictured, made.shader == shader { return made }
        let before = made
        #if canImport(UIKit)
            // The app takes the whole screen, held upright.
            let window = UIScreen.main.bounds.size
        #else
            // A Mac runs the tests alone.
            let window = CGSize(width: 390, height: 844)
        #endif
        let painting = await Task.detached(priority: .userInitiated) {
            Painting(pictured, shader: shader, window: window, after: before)
        }.value
        if let painting, !Task.isCancelled { made = painting }
        return painting
    }

    @ObservationIgnored private static var faces: [String: CTFontDescriptor] = [:]

    /// The face in the file `name`, `size` points large.
    static func face(named name: String, size: CGFloat) -> CTFont? {
        if faces[name] == nil, let file = file(name), let bytes = try? Data(contentsOf: file) {
            faces[name] = CTFontManagerCreateFontDescriptorFromData(bytes as CFData)
        }
        return faces[name].map { CTFontCreateWithFontDescriptor($0, size, nil) }
    }
}

// MARK: The link

extension Phone {
    /// The computer said how it looks. A theme shows whole: until its files are here, the one
    /// before it stays, or, when there is none, its colours alone.
    func tookLooks(_ said: Looks) {
        looksComing = said
        if looks == nil { wear(said) }
        ask(art: gallery.want(said.art))
    }

    func tookArt(_ name: String, from: Int, size: Int, _ piece: Data) {
        ask(art: gallery.took(name, from: from, size: size, piece))
    }

    func noArt(_ name: String) { ask(art: gallery.lacks(name)) }

    private func ask(art next: Ask?) {
        if let next { send(next) }
        if gallery.isWhole, let looksComing { wear(looksComing) }
    }

    private func wear(_ said: Looks) {
        guard looks != said else { return }
        looks = said
        keep.looks = said
        // Code shown now is coloured to be read on the ground it had.
        for file in colouredFiles.keys { askColours(of: file) }
    }
}
