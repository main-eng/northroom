import PhoneLink
import XCTest

@testable import PhoneScreens

/// A pairing link opened from outside the app: a web page or a message can hold one.
@MainActor
final class OpenedLinkTests: XCTestCase {
    private func link(_ name: String) -> String {
        "northroom://pair?key=\(String(repeating: "ab", count: 32))&code=code&name=\(name)"
    }

    /// A phone paired with a computer, with nothing written where the app keeps its own.
    private func paired() throws -> (Phone, Computer) {
        let mine = Computer(invite: try XCTUnwrap(Invite(link: link("Mine"))))
        let phone = Phone()
        phone.computer = mine
        return (phone, mine)
    }

    func testALinkIsOnlyOfferedWhileAComputerIsPaired() async throws {
        let (phone, mine) = try paired()
        await phone.opened(link: link("Theirs"))
        XCTAssertEqual(phone.computer, mine)
        XCTAssertEqual(phone.offered?.name, "Theirs")
        XCTAssertFalse(phone.pairing)
    }

    func testNoKeepsTheComputer() async throws {
        let (phone, mine) = try paired()
        await phone.opened(link: link("Theirs"))
        await phone.answer(offered: false)
        XCTAssertEqual(phone.computer, mine)
        XCTAssertNil(phone.offered)
    }

    func testWhatIsNoPairingLinkIsNotOffered() async throws {
        let (phone, _) = try paired()
        await phone.opened(link: "northroom://pair?name=Theirs")
        XCTAssertNil(phone.offered)
    }
}
