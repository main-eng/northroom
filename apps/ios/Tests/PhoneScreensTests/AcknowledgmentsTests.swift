import Foundation
import Testing

@testable import PhoneScreens

/// How the acknowledgments the app carries are read and cut for showing.
struct AcknowledgmentsTests {
    @Test func everyLineIsKeptInOrderAcrossThePieces() {
        let text = (1...7).map { "line \($0)" }.joined(separator: "\n") + "\n\nlast"
        let pieces = Acknowledgments.pieces(of: text, lines: 3)
        #expect(pieces.count == 3)
        #expect(pieces.joined(separator: "\n") == text)
        #expect(pieces[0] == "line 1\nline 2\nline 3")
    }

    @Test func theCarriedFileIsReadAndABuildWithoutItSaysSo() throws {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("acknowledgments-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let empty = try #require(Bundle(url: folder))
        #expect(Acknowledgments.carried(in: empty) == "This build carries no acknowledgments.")

        let carrying = folder.appendingPathComponent("carrying")
        try FileManager.default.createDirectory(at: carrying, withIntermediateDirectories: true)
        try "Acknowledgments: Northroom for iPhone".write(
            to: carrying.appendingPathComponent("Acknowledgments.txt"), atomically: true, encoding: .utf8)
        let bundle = try #require(Bundle(url: carrying))
        #expect(Acknowledgments.carried(in: bundle) == "Acknowledgments: Northroom for iPhone")
    }
}
