import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// The computer's theme on the phone: its files come a piece at a time and are kept by what they
/// hold, a widget's page takes its colours and its own background, and code is coloured for the
/// ground it stands on.
@MainActor
struct ThemeTests {
    private func forget(_ names: String...) {
        for name in names { Gallery.file(name).map { try? FileManager.default.removeItem(at: $0) } }
    }

    @Test func aFileComesInPiecesAndIsAskedForOnce() throws {
        let gallery = Gallery()
        let bytes = Data("a painting \(UUID())".utf8)
        let name = Gallery.name(of: bytes)
        defer { forget(name) }

        guard case .art(name, from: 0, length: let length)? = gallery.want([name]) else {
            Issue.record("it is asked for from its start")
            return
        }
        #expect(!gallery.isWhole)
        // One from before the link ended has no place here.
        #expect(gallery.took(name, from: 4, size: bytes.count, bytes[4...]) == nil)
        #expect(
            gallery.took(name, from: 0, size: bytes.count, bytes.prefix(6))
                == .art(name: name, from: 6, length: length))
        #expect(gallery.took(name, from: 6, size: bytes.count, bytes.dropFirst(6)) == nil)
        #expect(gallery.isWhole)
        #expect(try Data(contentsOf: #require(Gallery.file(name))) == bytes)

        // The next theme that names it finds it here.
        #expect(Gallery().want([name]) == nil)
    }

    @Test func whatIsDamagedOrGoneIsNotKeptAndHoldsNothingUp() throws {
        let gallery = Gallery()
        let (damaged, gone) = (String(repeating: "a", count: 32), String(repeating: "b", count: 32))
        defer { forget(damaged, gone) }
        #expect(gallery.want([damaged, gone]) != nil)
        guard case .art(gone, from: 0, length: _)? = gallery.took(damaged, from: 0, size: 3, Data("abc".utf8))
        else {
            Issue.record("the next is asked for")
            return
        }
        #expect(!FileManager.default.fileExists(atPath: try #require(Gallery.file(damaged)).path))
        #expect(gallery.lacks(gone) == nil)
        #expect(gallery.isWhole)
    }

    /// A name goes into a path, so it is a digest's digits and nothing else.
    @Test func aNameThatIsNoDigestIsNoFile() {
        #expect(Gallery.file("../../secret") == nil)
        #expect(Gallery.file("") == nil)
        #expect(Gallery().want(["../../secret"]) == nil)
    }

    private func skin(pictured: Bool) -> Skin {
        let picture = Pictured(picture: "a", worst: "#808080", scene: [])
        let dress = Dress(
            colors: ["panel": "#11223300", "background": "#44556600", "foreground": "#ffffffff"],
            picture: pictured ? picture : nil)
        return Skin(
            Look(
                accent: "#a52f1f", needsYou: "#a52f1f", finished: "#5c6b45", working: "#201c17",
                idle: "#5f584c", dress: dress))
    }

    @Test func aWidgetStandsOnWhatThePersonChose() throws {
        let over = skin(pictured: true)
        #expect(try #require(WidgetSkin(over, on: nil)).ground == nil)
        #expect(try #require(WidgetSkin(over, on: "theme")).colors["panel"] == "#11223300")
        #expect(try #require(WidgetSkin(over, on: "glass")).ground == "transparent")
        #expect(try #require(WidgetSkin(over, on: "none")).ground == "transparent")
        let solid = try #require(WidgetSkin(over, on: "solid"))
        #expect(solid.ground == "#112233")
        #expect(solid.colors["panel"] == "#112233")
        #expect(solid.colors["foreground"] == "#ffffffff")
        #expect(try #require(WidgetSkin(over, on: "linear-gradient(red, blue)")).ground == "linear-gradient(red, blue)")
        // There is no glass where there is no picture.
        #expect(try #require(WidgetSkin(skin(pictured: false), on: "glass")).ground == "#112233")
        // An older computer says no colours, and the page keeps its own.
        #expect(WidgetSkin(Skin(), on: "solid") == nil)
    }

    /// A background is any CSS the person's agent wrote: it can't end the script it is put in.
    @Test func aBackgroundStaysText() throws {
        let script = try #require(WidgetSkin(skin(pictured: true), on: "\"); alert(1); (\"")).script
        #expect(script.contains(#""\"); alert(1); (\"""#))
    }

    @Test func codeIsColouredForTheGlassItStandsOn() {
        let dress = Dress(
            colors: ["card": "#ffffff80", "muted": "#00000000", "ground": "#f5eedeae"],
            picture: Pictured(picture: "a", worst: "#000000", scene: []))
        let look = Look(
            accent: "#000000", needsYou: "#000000", finished: "#000000", working: "#000000",
            idle: "#000000", dress: dress)
        let grounds = Ground.pageCode.grounds(in: Looks(light: look, dark: look))
        #expect(grounds.light == "#808080")
        #expect(Ground.screen.grounds(in: Looks(light: look, dark: look)).dark == "#000000")
        // A chart hides the glass, and stands on the glass's own colour.
        #expect(Ground.chart.grounds(in: Looks(light: look, dark: look)).light == "#f5eede")
        #expect(RGBA("808080") == nil)
        #expect(RGBA("#12345") == nil)
    }
}
