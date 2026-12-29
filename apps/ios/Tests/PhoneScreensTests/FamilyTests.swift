#if os(macOS)
    import Foundation
    import PhoneLink
    import Testing

    @testable import PhoneScreens

    /// The person's devices as one set, over real links: a phone that pairs with a new computer tells
    /// each of the other, turns from one to the other, and takes one out on both.
    @MainActor
    @Suite(.serialized)
    struct FamilyTests {
        private nonisolated static let laptop = String(repeating: "a1", count: 32)
        private nonisolated static let desktop = String(repeating: "d2", count: 32)

        private func until(_ what: @autoclosure () async -> Bool, for seconds: Double = 8) async -> Bool {
            let end = Date().addingTimeInterval(seconds)
            while Date() < end {
                if await what() { return true }
                try? await Task.sleep(for: .milliseconds(10))
            }
            return await what()
        }

        private func phone() throws -> Phone {
            UserDefaults.standard.register(defaults: ["unlocked": true])
            let store = try #require(UserDefaults(suiteName: UUID().uuidString))
            return Phone(keep: Keep(store: store, key: Link.newSecret()))
        }

        private func knows(_ computer: StandInComputer, _ key: String) async -> Bool {
            await computer.devices?.members.contains { $0.key == key } == true
        }

        /// A phone paired with both, which shows the second.
        private func paired() async throws -> (Phone, StandInComputer, StandInComputer) {
            let first = try await StandInComputer(files: ["n1": .init(name: "l.txt", text: "l")], device: Self.laptop)
            let second = try await StandInComputer(files: ["n2": .init(name: "d.txt", text: "d")], device: Self.desktop)
            let phone = try phone()
            await phone.pair(link: await first.pairing)
            #expect(await until(phone.computer?.device == Self.laptop))
            await phone.pair(link: await second.pairing)
            #expect(await until(phone.computer?.device == Self.desktop))
            return (phone, first, second)
        }

        @Test func aNewComputerAndTheOldOneAreToldOfEachOther() async throws {
            let (phone, laptop, desktop) = try await paired()
            #expect(await until(await knows(desktop, Self.laptop)))
            #expect(await until(await knows(laptop, Self.desktop)))
            let own = try #require(Link.publicKey(of: phone.keep.secret()))
            #expect(await knows(laptop, own))
            #expect(phone.state == .connected && phone.computer?.device == Self.desktop)
            // Told once: nothing more is said while nothing changes.
            #expect(await until(phone.keep.setsTold.count == 1))
            await laptop.forgetAsked()
            phone.tellOthers()
            await phone.telling?.value
            #expect(await laptop.asked.isEmpty)
            await laptop.close()
            await desktop.close()
        }

        @Test func thePhoneTurnsFromOneToTheOtherAndFindsWhatItKeptOfEach() async throws {
            let (phone, laptop, desktop) = try await paired()
            #expect(phone.computers.count == 2)
            phone.bar = Bar()
            phone.bar.add(file: "/there/Plan.md")
            let there = phone.bar
            let other = try #require(phone.others.first)
            // The theme's pictures stay, as the person's computers look alike.
            let art = Data("a picture \(UUID())".utf8), name = Gallery.name(of: art)
            #expect(phone.gallery.want([name]) != nil && phone.gallery.took(name, from: 0, size: art.count, art) == nil)
            let file = try #require(Gallery.file(name))
            await phone.show(other)
            #expect(FileManager.default.fileExists(atPath: file.path))
            try FileManager.default.removeItem(at: file)
            #expect(phone.state == .connected && phone.computer?.device == Self.laptop && phone.bar != there)
            await phone.list(folder: nil)
            #expect(await until(phone.folders[Phone.top] != nil))
            guard case .listed(_, let items)? = phone.folders[Phone.top] else { throw CocoaError(.fileNoSuchFile) }
            #expect(items.map(\.id) == ["n1"])
            await phone.show(try #require(phone.others.first))
            #expect(phone.state == .connected && phone.computer?.device == Self.desktop && phone.bar == there)
            #expect(phone.folders.isEmpty)
            await laptop.close()
            await desktop.close()
        }

        @Test func aComputerForgottenOnThePhoneIsTakenOutOnTheOther() async throws {
            let (phone, laptop, desktop) = try await paired()
            #expect(await until(await knows(laptop, Self.desktop)))
            await phone.forget()
            #expect(phone.computer?.device == Self.laptop && phone.others.isEmpty && phone.state == .connected)
            #expect(await until(await laptop.devices?.gone?.map(\.key) == [Self.desktop]))
            #expect(await !knows(laptop, Self.desktop))
            await laptop.close()
            await desktop.close()
        }

        @Test func aPhoneThatWasTakenOutShowsTheComputerThatIsLeft() async throws {
            let (phone, laptop, desktop) = try await paired()
            await desktop.takeOutThePhone()
            await phone.rest()
            await phone.wake()
            #expect(await until(phone.computer?.device == Self.laptop && phone.state == .connected))
            #expect(phone.others.isEmpty && phone.notice?.contains("no longer knows this phone") == true)
            await laptop.close()
            await desktop.close()
        }

        @Test func aComputerThatHasNotHeardOfThePhoneIsAskedAgainAndNoOtherIsBelieved() async throws {
            let phone = try phone()
            let computer = try await StandInComputer(files: [:], device: Self.laptop)
            await phone.pair(link: await computer.pairing)
            #expect(await until(phone.computer?.device == Self.laptop))
            let stranger = DeviceSet.Member(
                key: Self.desktop, name: "X", joined: 1, at: .init(key: String(repeating: "ee", count: 32)))
            phone.heard(DeviceSet(members: [stranger]), from: try #require(phone.computer?.key))
            #expect(phone.others.isEmpty)
            await computer.close()
        }
    }
#endif
