import ImageIO
import PhoneLink
import SwiftUI
import Testing
import UniformTypeIdentifiers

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

    /// Keeps `bytes` as a file of a theme's. Returns its name.
    private func keep(_ bytes: Data) throws -> String {
        let gallery = Gallery()
        let name = Gallery.name(of: bytes)
        _ = gallery.want([name])
        _ = gallery.took(name, from: 0, size: bytes.count, bytes)
        try #require(gallery.isWhole)
        return name
    }

    /// A shader that takes what the computer's takes, and draws white. Each is a file of its own, as
    /// tests that run at once each take theirs away.
    private var shader: Data {
        get throws {
            let source = """
                // \(UUID())
                using namespace metal;
                vertex float4 cover(uint at [[vertex_id]]) { return float4(at == 1 ? 3 : -1, at == 2 ? 3 : -1, 0, 1); }
                fragment float4 white() { return float4(1); }
                """
            return try JSONEncoder().encode(
                ["source": "#include <metal_stdlib>\n" + source, "cover": "cover", "frost": "white", "shade": "white"])
        }
    }

    private func picture(_ width: Int, _ height: Int) throws -> Data {
        let context = try #require(
            CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
        let bytes = NSMutableData()
        let file = try #require(CGImageDestinationCreateWithData(bytes, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(file, try #require(context.makeImage()), nil)
        try #require(CGImageDestinationFinalize(file))
        return bytes as Data
    }

    private func pictured(_ name: String) -> Pictured {
        Pictured(picture: name, worst: "#808080", scene: Array(repeating: 0, count: 80))
    }

    /// Metal ends the app over a texture longer than the GPU takes.
    @Test func aStripOfAPictureIsDrawnFromLessOfIt() async throws {
        let (strip, shader) = try (keep(picture(17000, 100)), keep(shader))
        defer { forget(strip, shader) }
        let painting = try #require(await Gallery().painting(pictured(strip), shader: shader))
        #expect(painting.scene.picture.width == 8192 && painting.scene.picture.height == 48)
    }

    /// Clear glass shows the painting's lines, which a small copy has none of.
    @Test func theClearerTheGlassTheLargerThePaintingBehindIt() async throws {
        let (here, shader) = try (keep(picture(40, 80)), keep(shader))
        defer { forget(here, shader) }
        let scene = try #require(await Gallery().painting(pictured(here), shader: shader)).scene
        let numbers = [Float](repeating: 0, count: 212)
        let window = CGSize(width: 40, height: 80)
        func wide(_ blur: Pictured.Blur?) -> Int? {
            scene.frosted(numbers, blur: blur, window: window)?.width
        }
        #expect(wide(nil) == 10, "a computer from before says nothing")
        #expect(wide(.init(level: 5.2, shrinks: 8)) == 10)
        #expect(wide(.init(level: 0, shrinks: 1)) == 80)
        #expect(wide(.init(level: 0, shrinks: 0)) == 80, "a computer may say anything")
    }

    @Test func aPaintingThatIsNotMadeLeavesTheLast() async throws {
        let (here, shader) = try (keep(picture(40, 80)), keep(shader))
        defer { forget(here, shader) }
        let gallery = Gallery()
        let made = try #require(await gallery.painting(pictured(here), shader: shader))
        #expect(await gallery.painting(pictured("abcd"), shader: shader) == nil)
        #expect(await gallery.painting(pictured(here), shader: shader) === made)
    }

    #if os(macOS)
        /// Says whether the skin around it has its painting.
        private struct Probe: View {
            let phone: Phone
            var phase: ScenePhase
            let told: (Bool) -> Void

            private struct Told: View {
                let told: (Bool) -> Void
                @Environment(\.skin) private var skin
                var body: some View {
                    Color.clear.onChange(of: skin.painting != nil, initial: true) { told($1) }
                }
            }

            var body: some View {
                Told(told: told).modifier(Skinned(phone: phone)).environment(\.scenePhase, phase)
            }
        }

        /// The GPU takes nothing from an app behind others. Here the picture is what lacks.
        @Test func aPaintingNotMadeBehindOthersIsMadeInFront() async throws {
            let (bytes, shader) = try (picture(41, 80), keep(shader))
            let name = Gallery.name(of: bytes)
            defer { forget(name, shader) }
            let look = Look(
                accent: "#000000", needsYou: "#000000", finished: "#000000", working: "#000000",
                idle: "#000000", dress: Dress(colors: [:], picture: pictured(name)))
            let phone = Phone()
            phone.looks = Looks(light: look, dark: look, shader: shader)
            var painted = false
            _ = NSApplication.shared
            let view = NSHostingView(rootView: Probe(phone: phone, phase: .background) { painted = $0 })
            let window = NSWindow(
                contentRect: CGRect(x: 0, y: 0, width: 100, height: 100), styleMask: .borderless,
                backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = view
            window.orderFrontRegardless()
            defer { window.close() }
            try await Task.sleep(for: .milliseconds(500))
            _ = try keep(bytes)
            #expect(!painted)
            view.rootView.phase = .active
            for _ in 0..<100 where !painted { try await Task.sleep(for: .milliseconds(50)) }
            #expect(painted)
        }
    #endif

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
