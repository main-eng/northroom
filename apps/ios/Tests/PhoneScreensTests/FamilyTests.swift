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
        private func paired(
            desktopJoined: UInt64 = 1
        ) async throws -> (Phone, StandInComputer, StandInComputer) {
            let first = try await StandInComputer(files: ["n1": .init(name: "l.txt", text: "l")], device: Self.laptop)
            let second = try await StandInComputer(
                files: ["n2": .init(name: "d.txt", text: "d")], device: Self.desktop, joined: desktopJoined)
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

        /// The desktop's clock is an hour ahead.
        @Test func aComputerIsTakenOutAndPairedAgainWhateverTimeItHas() async throws {
            let ahead = DeviceSet.now() + 3_600_000
            let (phone, laptop, desktop) = try await paired(desktopJoined: ahead)
            #expect(await until(await knows(laptop, Self.desktop)))
            await phone.forget()
            #expect(await until(await laptop.devices?.gone == [.init(key: Self.desktop, when: ahead)]))
            #expect(await !knows(laptop, Self.desktop))
            await phone.pair(link: await desktop.pairing)
            #expect(await until(await knows(laptop, Self.desktop)))
            #expect(phone.computer?.joined == ahead + 1 && phone.keep.gone.isEmpty)
            #expect(await laptop.devices?.gone == nil)
            await laptop.close()
            await desktop.close()
        }

        @Test func aComputerThatHasNotHeardThatThePhoneIsBackIsAskedAgain() async throws {
            let (phone, laptop, desktop) = try await paired()
            #expect(await until(await knows(laptop, Self.desktop)))
            let own = try #require(Link.publicKey(of: phone.keep.secret()))
            // The phone goes by the latest time that any of them says it was paired.
            let back = phone.keep.joined + 5_000
            await laptop.says(own, joined: back)
            await phone.show(try #require(phone.others.first))
            #expect(await until(phone.keep.joined == back))
            await desktop.takeOutThePhone(at: back - 1)
            await phone.telling?.value
            phone.keep.setsTold = [:]
            phone.tellOthers()
            await phone.telling?.value
            #expect(await desktop.asked.last == "hello" && phone.others.count == 1)
            await phone.show(try #require(phone.others.first))
            #expect(phone.computer?.device == Self.desktop && phone.state == .unreachable && phone.others.count == 1)
            // Taken out as it was paired last, or since.
            await desktop.takeOutThePhone(at: back)
            await phone.wake()
            #expect(await until(phone.computer?.device == Self.laptop && phone.state == .connected))
            #expect(phone.others.isEmpty)
            await laptop.close()
            await desktop.close()
        }

        @Test func aComputerFromBeforeDevicesWereASetIsNotTakenToHaveBeenTold() async throws {
            let phone = try phone()
            let old = try await StandInComputer(files: [:])
            let desktop = try await StandInComputer(files: [:], device: Self.desktop)
            await phone.pair(link: await old.pairing)
            await phone.pair(link: await desktop.pairing)
            #expect(await until(phone.computer?.device == Self.desktop && phone.others.count == 1))
            await phone.telling?.value
            #expect(await old.asked.contains("hello") && phone.keep.setsTold.isEmpty)
            await old.close()
            await desktop.close()
        }

        /// It is another device, by another key, once it is paired again.
        @Test func aPhoneThatForgetsItsLastComputerIsListedThereNoMore() async throws {
            let phone = try phone()
            let computer = try await StandInComputer(files: [:], device: Self.laptop)
            await phone.pair(link: await computer.pairing)
            let own = try #require(Link.publicKey(of: phone.keep.secret()))
            #expect(await until(await knows(computer, own)))
            await phone.forget()
            #expect(phone.computer == nil)
            #expect(await until(await !knows(computer, own)))
            #expect(await computer.devices?.gone?.map(\.key) == [own])
            await computer.close()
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
