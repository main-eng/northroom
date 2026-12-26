import CoreGraphics
import Testing

@testable import PhoneScreens

/// A widget of Home moved by a finger: how the cards draw back, where the one held would land, and
/// where Home is left.
struct MovingTests {
    /// 1,612 points of cards, in a screen 700 points tall that begins 50 under the window's top.
    private let stack = Stack(cards: [("a", 176), ("b", 200), ("c", 500), ("d", 700)])
    private let room = CGRect(x: 0, y: 50, width: 390, height: 700)

    private func held(_ path: String, at y: CGFloat, top: CGFloat = 62) -> Moving {
        let finger = CGPoint(x: 195, y: y)
        return Moving(path: path, order: stack.paths, finger: finger, began: finger, top: top)
    }

    /// Where the middle of the card `path` is drawn in the window.
    private func middle(_ path: String, _ moving: Moving) -> CGPoint {
        let own = stack.place(of: path), offset = moving.offset(of: path, in: stack, room: room)
        let scale = moving.scale(stack, in: room)
        return CGPoint(
            x: room.midX + scale * offset.width,
            y: moving.top + moving.shift(stack, in: room) + scale * (own.top + own.height / 2 + offset.height))
    }

    @Test func theCardsStandOneUnderAnother() {
        #expect(stack.height == 1612)
        #expect(stack.place(of: "c") == (400, 500))
        #expect(stack.path(at: 180) == nil && stack.path(at: 190) == "b" && stack.path(at: -1) == nil)
        #expect(Stack(cards: []).height == 0)
    }

    @Test func allOfThemFitTheScreenWhileOneIsMoved() {
        // Home was scrolled a long way down.
        let moving = held("d", at: 400, top: -900)
        let scale = moving.scale(stack, in: room), top = moving.top + moving.shift(stack, in: room)
        #expect(abs(top - 62) < 0.01 && abs(top + scale * stack.height - 738) < 0.01)
        // Few that fit already stay as large as they are.
        #expect(moving.scale(stack.ordered(["a", "b"]), in: room) == 1)
    }

    @Test func theOneHeldIsUnderTheFinger() {
        var moving = held("d", at: 400, top: -900)
        moving.follow(CGPoint(x: 90, y: 333), in: stack, room: room)
        let middle = middle("d", moving)
        #expect(abs(middle.x - 90) < 0.01 && abs(middle.y - 333) < 0.01)
    }

    @Test func itLandsNearestToTheFingerAndTheOthersMakeWay() {
        var moving = held("d", at: 700)
        moving.follow(CGPoint(x: 195, y: 705), in: stack, room: room)
        #expect(moving.order == ["a", "b", "c", "d"], "a finger that only trembles moves nothing")
        moving.follow(CGPoint(x: 195, y: 60), in: stack, room: room)
        #expect(moving.order == ["d", "a", "b", "c"])
        #expect(moving.offset(of: "a", in: stack, room: room).height == 712)
        moving.follow(CGPoint(x: 195, y: 740), in: stack, room: room)
        #expect(moving.order == stack.paths)
        #expect(moving.offset(of: "a", in: stack, room: room) == .zero)
        // Every place can be reached, each once on the way down.
        var places: [Int] = []
        for y in stride(from: 50.0, through: 750, by: 1) {
            moving.follow(CGPoint(x: 195, y: y), in: stack, room: room)
            let at = moving.order.firstIndex(of: "d") ?? -1
            if places.last != at { places.append(at) }
        }
        #expect(places == [0, 1, 2, 3])
    }

    /// Let go, each is drawn at its own size where it will stand, and the one moved is in sight.
    @Test func homeIsLeftWhereTheWidgetShows() {
        var moving = held("a", at: 200)
        moving.follow(CGPoint(x: 195, y: 740), in: stack, room: room)
        #expect(moving.order == ["b", "c", "d", "a"])
        // The scroll view can go this far down.
        moving.land(in: stack, room: room, up: 0, down: 980)
        #expect(moving.landing == 980 && moving.scale(stack, in: room) == 1)
        let now = stack.ordered(moving.order)
        for path in stack.paths {
            let place = now.place(of: path)
            #expect(abs(middle(path, moving).y - (62 - 980 + place.top + place.height / 2)) < 0.01)
        }
        // One that shows already leaves Home as it is.
        var near = held("a", at: 200)
        near.follow(CGPoint(x: 195, y: 160), in: stack, room: room)
        near.land(in: stack, room: room, up: 0, down: 980)
        #expect(near.landing == 0)
        // One moved up from the end takes Home up, no further than its top.
        var up = held("d", at: 700, top: -900)
        up.follow(CGPoint(x: 195, y: 60), in: stack, room: room)
        up.land(in: stack, room: room, up: 962, down: 0)
        #expect(up.landing == -962)
    }
}
