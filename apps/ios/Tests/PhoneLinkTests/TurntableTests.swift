import Foundation
import Testing

@testable import PhoneLink

/// A model is turned here as the computer turns it (`model::look`): the same numbers, so the
/// phone's frame at rest is the computer's still.
struct TurntableTests {
    /// A unit cube's framing as the computer works it out: centred on (0.5, 0.5, 0.5), scaled to
    /// fill 0.7 of the 1024-unit stage, its cut square around it.
    let framing: [Float] = [0.5, 0.5, 0.5, 400, 0, 0.05, 0.6]

    @Test func aDragTurnsAboutUpAndTipsNoFurtherThanUpright() {
        var look = Turntable.rest
        look.dragTurn(across: 400, down: 0, side: 400, now: 0)
        #expect(abs(look.yaw - (-35 * .pi / 180 + .pi)) < 1e-5)
        look.dragTurn(across: 0, down: 10_000, side: 400, now: 0.1)
        #expect(look.pitch == .pi / 2)
        look.dragTurn(across: 0, down: -20_000, side: 400, now: 0.2)
        #expect(look.pitch == -.pi / 2)
    }

    @Test func aTurnLetGoWhileMovingSpinsOnAndSlowsToAStop() {
        var look = Turntable.rest
        look.dragTurn(across: 20, down: 0, side: 400, now: 1)
        look.dragTurn(across: 20, down: 0, side: 400, now: 1.016)
        look.letGo(now: 1.02)
        #expect(look.moving)
        let before = look.yaw
        look.step(0.016)
        #expect(look.yaw > before)
        for _ in 0..<400 { look.step(0.016) }
        #expect(!look.moving)
        var held = Turntable.rest
        held.dragTurn(across: 20, down: 0, side: 400, now: 1)
        held.dragTurn(across: 20, down: 0, side: 400, now: 1.016)
        held.letGo(now: 1.2)
        #expect(!held.moving)
    }

    @Test func aZoomStaysInItsBoundsAndADoubleTapComesBackToTheStill() {
        var look = Turntable.rest
        look.zoom(by: 1000, at: (0, 0))
        #expect(look.zoom == 12)
        look.zoom(by: 0.0001, at: (0, 0))
        #expect(look.zoom == 0.5)
        look.dragMove(across: 100, down: 50, side: 400)
        look.dragTurn(across: 300, down: 40, side: 400, now: 3)
        look.letGo(now: 4)
        look.goBack()
        for _ in 0..<200 { look.step(0.016) }
        #expect(look.atRest)
    }

    @Test func atRestTheFrameIsTheComputersAndATurnChangesOnlyWhereItGoes() {
        var rest = [Float](repeating: 0, count: 84)
        rest.replaceSubrange(0..<16, with: Turntable.rest.model(framing: framing))
        rest.replaceSubrange(16..<32, with: Turntable.rest.turn)
        rest[60] = 3
        let frame = Turntable.rest.frame(rest, framing: framing)
        #expect(Array(frame[0..<32]) == Array(rest[0..<32]))
        #expect(frame[48] == 1 / 0.6)
        var turned = Turntable.rest
        turned.dragTurn(across: 50, down: 0, side: 400, now: 0)
        let moved = turned.frame(rest, framing: framing)
        #expect(Array(moved[0..<16]) != Array(rest[0..<16]))
        #expect(moved[60] == 3, "the lights stay where they are")
    }

    @Test func aSceneIsReadAsItsHeadAndTheDataItPlaces() throws {
        let head =
            ##"{"shader":{"source":"src","vertex":"vertex_","fragment":"fragment_"},"framing":[0,0,0,1,0,0,1],"frame":[\##(Array(repeating: "0", count: 84).joined(separator: ","))],"studio":[{"data":[0,8],"width":1,"height":1}],"dfg":{"data":[8,4],"width":1,"height":1},"textures":[],"parts":[{"corners":[12,72],"indices":[84,12],"count":3,"material":[\##(Array(repeating: "0", count: 68).joined(separator: ","))],"maps":[-1,-1,-1,-1,-1],"blended":false,"middle":[0,0,0]}]}"##
        let headBytes = Data(head.utf8)
        var bytes = Data()
        let length = UInt32(headBytes.count)
        bytes.append(contentsOf: (0..<4).map { UInt8((length >> ($0 * 8)) & 0xff) })
        bytes.append(headBytes)
        bytes.append(Data(repeating: 7, count: 96))
        let scene = try #require(ModelScene(bytes))
        #expect(scene.shader.vertex == "vertex_")
        #expect(scene.bytes(scene.parts[0].indices).count == 12)
        // Data placed past the end is no scene.
        #expect(ModelScene(bytes.prefix(bytes.count - 1)) == nil)
    }
}
