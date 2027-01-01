#if os(macOS)
    import AppKit
    import PhoneLink
    import SwiftUI
    import Testing

    @testable import PhoneScreens

    /// Files open on the phone while the link comes and goes, over a real link: what an agent wrote
    /// meanwhile is read, and never written over unseen; what was asked with no link is asked once
    /// there is one; and a computer that started again finds every file it had.
    @MainActor
    @Suite(.serialized)
    struct OpenFilesTests {
        private nonisolated static let notes = "n1", plan = "p1", folder = "f1"

        /// A phone connected to a computer with a text file and a PDF in a folder.
        private func connected() async throws -> (Phone, StandInComputer) {
            // The question about notices is for an app, which a test is not.
            UserDefaults.standard.register(defaults: ["unlocked": true])
            let computer = try await StandInComputer(files: [
                Self.folder: .init(name: "Work", text: "", isFolder: true),
                Self.notes: .init(name: "notes.txt", folder: Self.folder, text: "first"),
                Self.plan: .init(name: "plan.pdf", folder: Self.folder, text: "%PDF"),
            ])
            let phone = Phone(
                keep: Keep(store: try #require(UserDefaults(suiteName: UUID().uuidString)), key: Link.newSecret()))
            await phone.pair(link: await computer.pairing)
            try #require(phone.state == .connected)
            return (phone, computer)
        }

        private func until(_ what: @autoclosure () async -> Bool, for seconds: Double = 6) async -> Bool {
            let end = Date().addingTimeInterval(seconds)
            while Date() < end {
                if await what() { return true }
                try? await Task.sleep(for: .milliseconds(10))
            }
            return await what()
        }

        private func item(_ id: String, on phone: Phone) async throws -> Item {
            await phone.list(folder: nil)
            #expect(await until(phone.folders[Phone.top] != nil))
            await phone.list(folder: Self.folder)
            #expect(await until(phone.folders[Self.folder] != nil))
            guard case .listed(_, let items)? = phone.folders[Self.folder] else { throw CocoaError(.fileNoSuchFile) }
            return try #require(items.first { $0.id == id })
        }

        /// `screen` as the app shows it.
        private func show(_ screen: some View, on phone: Phone) -> NSWindow {
            let window = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 390, height: 700), styleMask: [.titled], backing: .buffered,
                defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: screen.environment(phone))
            window.layoutIfNeeded()
            return window
        }

        private func editor(in window: NSWindow) -> NSTextView? { find(NSTextView.self, in: window) }

        private func find<V: NSView>(_ kind: V.Type, in window: NSWindow) -> V? {
            func find(_ view: NSView?) -> V? {
                view.flatMap { ($0 as? V) ?? $0.subviews.lazy.compactMap(find).first }
            }
            window.layoutIfNeeded()
            return find(window.contentView)
        }

        private func type(_ words: String, in window: NSWindow) throws {
            let text = try #require(editor(in: window))
            text.insertText(words, replacementRange: NSRange(location: text.string.utf16.count, length: 0))
        }

        @Test func whatAnAgentWroteWhileThePhoneWasAwayIsReadAndNotWrittenOver() async throws {
            let (phone, computer) = try await connected()
            let window = show(FileScreen(item: try await item(Self.notes, on: phone)), on: phone)
            #expect(await until(editor(in: window)?.string == "first"))
            await phone.rest()
            await computer.write("the agent's work", to: Self.notes)
            await phone.wake()
            #expect(await until(editor(in: window)?.string == "the agent's work"))
            try type("!", in: window)
            #expect(await until(await computer.text(of: Self.notes) == "the agent's work!"))
            #expect(await until(phone.saves[Self.notes] == .saved))
            await computer.close()
        }

        @Test func aPageOpenedByItsPathFollowsTooAndIsNotWrittenOver() async throws {
            let (phone, computer) = try await connected()
            let window = show(LinkedScreen(file: LinkedFile(path: "Work/notes.txt"), inTab: true), on: phone)
            #expect(await until(editor(in: window)?.string == "first"))
            await phone.rest()
            await computer.write("the agent's work", to: Self.notes)
            await phone.wake()
            #expect(await until(editor(in: window)?.string == "the agent's work"))
            try type("!", in: window)
            #expect(await until(await computer.text(of: Self.notes) == "the agent's work!"))
            await computer.close()
        }

        /// Words typed with no link are kept, and the agent's too: the person is told.
        @Test func wordsTypedWhileAwayAndTheAgentsAreBothKept() async throws {
            let (phone, computer) = try await connected()
            let window = show(FileScreen(item: try await item(Self.notes, on: phone)), on: phone)
            #expect(await until(editor(in: window)?.string == "first"))
            await phone.rest()
            await computer.write("the agent's work", to: Self.notes)
            try type(" and mine", in: window)
            await phone.wake()
            #expect(await until(phone.saves[Self.notes] == .kept))
            #expect(editor(in: window)?.string == "first and mine")
            #expect(await computer.text(of: Self.notes) == "the agent's work")
            // More is typed, and then the file is read again: it stays as the agent left it.
            try type(" more", in: window)
            try await Task.sleep(for: .milliseconds(100))
            phone.reload(try await item(Self.notes, on: phone))
            #expect(await until(editor(in: window)?.string == "the agent's work"))
            try await Task.sleep(for: .seconds(1.3))
            #expect(await computer.text(of: Self.notes) == "the agent's work")
            await computer.close()
        }

        @Test func wordsTypedWhileAwayAreWrittenOnceThereIsALink() async throws {
            let (phone, computer) = try await connected()
            let window = show(FileScreen(item: try await item(Self.notes, on: phone)), on: phone)
            #expect(await until(editor(in: window)?.string == "first"))
            await phone.rest()
            try type(" and mine", in: window)
            try await Task.sleep(for: .seconds(1.3))
            await phone.wake()
            #expect(await until(await computer.text(of: Self.notes) == "first and mine"))
            #expect(editor(in: window)?.string == "first and mine")
            await computer.close()
        }

        @Test(arguments: [notes, plan])
        func aFileOpenedWithNoLinkComesOnceThereIsOne(_ file: String) async throws {
            let (phone, computer) = try await connected()
            let item = try await item(file, on: phone)
            await phone.rest()
            let window = show(FileScreen(item: item), on: phone)
            try await Task.sleep(for: .milliseconds(200))
            await phone.wake()
            if file == Self.notes {
                #expect(await until(editor(in: window)?.string == "first"))
            } else {
                #expect(await until(phone.paged[file] == .pages(width: 600, height: 800, count: 1)))
            }
            window.close()
            await computer.close()
        }

        @Test func aComputerThatStartedAgainFindsWhatIsOpen() async throws {
            let (phone, computer) = try await connected()
            let item = try await item(Self.notes, on: phone)
            let plan = try await self.item(Self.plan, on: phone)
            let text = show(FileScreen(item: item), on: phone), pages = show(FileScreen(item: plan), on: phone)
            #expect(await until(editor(in: text)?.string == "first"))
            #expect(await until(phone.paged[Self.plan] == .pages(width: 600, height: 800, count: 1)))
            // An agent wrote both anew, so the computer knows them by other names once it starts again.
            await phone.rest()
            await computer.forgetAsked()
            await computer.write("the agent's work", to: Self.notes)
            await computer.write("%PDF 2", to: Self.plan)
            await phone.wake()
            #expect(await until(editor(in: text)?.string == "the agent's work"))
            // Both are read anew by the names they had, which on a busy machine can be a while apart.
            #expect(await until(await computer.asked.contains("pages p1")))
            await computer.forgetAsked()
            try await Task.sleep(for: .seconds(1.1))
            await computer.startAgain()
            #expect(await until(await computer.asked.contains("pages p1-2")))
            #expect(await !computer.asked.contains("pages p1"))
            try await Task.sleep(for: .milliseconds(300))
            #expect(phone.paged[Self.plan] == .pages(width: 600, height: 800, count: 1))
            try type("!", in: text)
            #expect(await until(await computer.text(of: Self.notes) == "the agent's work!"))
            #expect(editor(in: text)?.string == "the agent's work!")
            await phone.list(folder: Self.folder)
            try await Task.sleep(for: .milliseconds(200))
            #expect(phone.folders[Self.folder] != .gone)
            pages.close()
            await computer.close()
        }

        @Test func aFolderOpenInAComputerThatStartedAgainIsNotGone() async throws {
            let (phone, computer) = try await connected()
            _ = try await item(Self.notes, on: phone)
            try await Task.sleep(for: .seconds(1.1))
            await computer.startAgain()
            #expect(await until(await computer.asked.filter { $0 == "hello" }.count == 2))
            #expect(await until(phone.state == .connected))
            await phone.list(folder: Self.folder)
            try await Task.sleep(for: .milliseconds(300))
            #expect(phone.folders[Self.folder] != .gone)
            await computer.close()
        }

        @Test func aCommandWrittenWithNoLinkStaysToBeSentOnceThereIsOne() async throws {
            let (phone, computer) = try await connected()
            let window = show(TerminalScreen(session: "s1"), on: phone)
            #expect(await until(find(NSTextField.self, in: window) != nil))
            let field = try #require(find(NSTextField.self, in: window))
            window.makeFirstResponder(field)
            await phone.rest()
            field.currentEditor()?.insertText("make tea")
            field.currentEditor()?.doCommand(by: #selector(NSResponder.insertNewline(_:)))
            try await Task.sleep(for: .milliseconds(200))
            #expect(field.stringValue == "make tea")
            await phone.wake()
            #expect(phone.state == .connected)
            window.layoutIfNeeded()
            window.makeFirstResponder(field)
            field.currentEditor()?.doCommand(by: #selector(NSResponder.insertNewline(_:)))
            #expect(await until(await computer.asked.contains("type make tea")))
            #expect(await until(await computer.asked.contains("press")))
            #expect(await until(field.stringValue.isEmpty))
            window.close()
            await computer.close()
        }

        @Test func aComputerThatHangsUpAtOnceIsNotDialledForEver() async throws {
            let (phone, computer) = try await connected()
            await computer.startAgain()
            #expect(await until(phone.state == .unreachable))
            try await Task.sleep(for: .milliseconds(500))
            #expect(await computer.asked.filter { $0 == "hello" }.count == 1)
            await phone.wake()
            #expect(phone.state == .connected)
            await computer.close()
        }

        @Test func aComputerForgottenWhileItIsDialledStaysForgotten() async throws {
            let (phone, computer) = try await connected()
            await phone.rest()
            await computer.hold(true)
            let dialling = Task { await phone.wake() }
            try await Task.sleep(for: .milliseconds(200))
            await phone.forget()
            await computer.hold(false)
            await dialling.value
            #expect(phone.computer == nil && phone.keep.computer == nil && phone.state != .connected)
            await computer.close()
        }

        @Test(arguments: [true, false])
        func aCodeThatDoesNotWorkLeavesThePhoneWithItsComputer(_ answers: Bool) async throws {
            let (phone, computer) = try await connected()
            let mine = try #require(phone.computer), key = phone.keep.secret()
            let other = try await StandInComputer(files: [:], isSpent: true)
            let link = await other.pairing
            if !answers { await other.close() }
            await phone.opened(link: link)
            await phone.answer(offered: true)
            #expect(phone.computer == mine && phone.keep.computer == mine && phone.keep.secret() == key)
            #expect(phone.state == .connected && !phone.pairing)
            #expect(phone.notice?.contains("still shows Stand-in") == true)
            // It is the same link, or one made anew with the key the computer knows.
            await phone.list(folder: nil)
            #expect(await until(phone.folders[Phone.top] != nil))
            await other.close()
            await computer.close()
        }

        @Test func aCodeThatWorksShowsThatComputerAndKeepsTheOther() async throws {
            let (phone, computer) = try await connected()
            let mine = try #require(phone.computer), key = phone.keep.secret()
            let other = try await StandInComputer(files: [Self.notes: .init(name: "theirs.txt", text: "theirs")])
            await phone.pair(link: await other.pairing)
            #expect(phone.state == .connected && phone.notice == nil && phone.keep.computer == phone.computer)
            #expect(phone.keep.secret() == key, "the person's devices know it by one key")
            #expect(phone.others.map(\.key) == [mine.key] && phone.keep.others == phone.others)
            #expect(await until(await computer.linked == 0))
            // The key kept is the one the new computer knows.
            await phone.rest()
            await phone.wake()
            await phone.list(folder: nil)
            #expect(await until(phone.folders[Phone.top] != nil))
            #expect(await other.asked.contains("hello"))
            await other.close()
            await computer.close()
        }

        @Test func aPhonePutAwayAsItPairsHoldsNoLinkAndIsPaired() async throws {
            let (phone, computer) = try await connected()
            let other = try await StandInComputer(files: [:])
            await other.hold(true)
            let link = await other.pairing
            let pairing = Task { await phone.pair(link: link) }
            #expect(await until(await other.linked == 1))
            await phone.rest()
            await other.hold(false)
            await pairing.value
            #expect(await until(await other.linked == 0))
            #expect(phone.state != .connected && phone.keep.computer == phone.computer)
            await phone.wake()
            #expect(phone.state == .connected)
            #expect(await other.asked.contains("hello"))
            await other.close()
            await computer.close()
        }
    }
#endif
