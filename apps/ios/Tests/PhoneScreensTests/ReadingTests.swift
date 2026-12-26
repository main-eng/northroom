import CoreGraphics
import Testing

@testable import PhoneScreens

/// When the buttons over an opened file or a conversation are away.
struct ReadingTests {
    /// Moves the finger through `places`, and says whether the buttons were away at each.
    private func away(_ reading: inout Reading, _ places: [CGFloat], past: Bool = true) -> [Bool] {
        reading.touched()
        return places.map {
            reading.moved(to: $0, past: past)
            return reading.away
        }
    }

    @Test func theyGoAsItIsReadOnAndAreBackAsItIsScrolledBack() {
        var reading = Reading()
        #expect(away(&reading, [600, 595, 590, 500]) == [false, false, true, true])
        // Slowly too: what counts is how far the finger came, not how fast.
        #expect(away(&reading, [400, 403, 406, 409, 412]) == [true, true, true, false, false])
    }

    @Test func aShakingFingerChangesNothing() {
        var reading = Reading()
        #expect(away(&reading, [600, 594, 600, 593, 601, 595]) == Array(repeating: false, count: 6))
    }

    @Test func aTurnIsMeasuredFromWhereTheFingerTurned() {
        var reading = Reading()
        #expect(away(&reading, [600, 500, 300, 305, 309]) == [false, true, true, true, false])
    }

    @Test func theyStayUntilWhatIsUnderThemIsRead() {
        var reading = Reading()
        #expect(away(&reading, [600, 580, 560], past: false) == [false, false, false])
        reading.moved(to: 555, past: true)
        #expect(reading.away)
        reading.top()
        #expect(!reading.away)
    }
}
