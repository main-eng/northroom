import Foundation
import Testing

@testable import PhoneLink

// Run with `swift test`, which needs Xcode.
struct PhoneLinkTests {
    let key = String(repeating: "ab", count: 32)

    func text(_ ask: Ask) -> String {
        String(decoding: ask.encoded(), as: UTF8.self)
    }

    @Test func aPairingLinkIsReadWithItsEscapes() throws {
        let link =
            "northroom://pair?key=\(key)&code=c0de&name=Tanner%27s%20Mac"
            + "&relay=https%3A%2F%2Frelay.example.com%2F&at=192.168.1.65%3A4433"
            + "&at=%5B2600%3A%3A1%5D%3A4433&colour=blue"
        let invite = try #require(Invite(link: link))
        #expect(invite.key == key)
        #expect(invite.code == "c0de")
        #expect(invite.host == "Tanner's Mac")
        #expect(invite.relay == "https://relay.example.com/")
        #expect(invite.direct == ["192.168.1.65:4433", "[2600::1]:4433"])
    }

    /// The computer's program listens at another port after it starts again, so a phone that kept
    /// only what the pairing link said went through the relay from then on.
    @Test func theAddressTheComputerWasReachedAtIsTheFirstToDial() throws {
        let link = "northroom://pair?key=\(key)&code=c&at=192.168.1.65%3A4433&at=%5B2600%3A%3A1%5D%3A4433"
        var computer = Computer(invite: try #require(Invite(link: link)))
        computer.reached(at: "[2600::1]:5000")
        #expect(computer.direct == ["[2600::1]:5000", "192.168.1.65:4433"])
        computer.reached(at: "10.0.0.2:5000")
        #expect(computer.direct == ["10.0.0.2:5000", "[2600::1]:5000", "192.168.1.65:4433"])
        computer.reached(at: "10.0.0.2:5000")
        #expect(computer.direct.count == 3)
        for number in 0..<20 { computer.reached(at: "10.0.1.\(number):5000") }
        #expect(computer.direct.count == Computer.addressesMost && computer.direct[0] == "10.0.1.19:5000")
    }

    @Test func whatIsNotAPairingLinkIsRefused() {
        #expect(Invite(link: "https://example.com/?key=\(key)&code=c0de") == nil)
        #expect(Invite(link: "northroom://pair?code=c0de") == nil)
        #expect(Invite(link: "northroom://pair?key=\(key)") == nil)
        #expect(Invite(link: "northroom://pair?key=short&code=c0de") == nil)
    }

    @Test func asksAreTheJSONTheComputerReads() {
        #expect(text(.hello) == #"{"type":"hello"}"#)
        #expect(text(.start) == #"{"type":"start"}"#)
        #expect(
            text(.compose(token: "t1", program: "claude"))
                == #"{"program":"claude","token":"t1","type":"compose"}"#)
        #expect(text(.list(folder: nil)) == #"{"type":"list"}"#)
        #expect(
            text(.keys(session: "s1", text: "ls"))
                == #"{"session":"s1","text":"ls","type":"keys"}"#)
        #expect(
            text(.read(file: "p1", from: 5, length: 9))
                == #"{"file":"p1","from":5,"length":9,"type":"read"}"#)
        #expect(
            Tell(Data(#"{"type":"bytes","file":"p1","from":0,"size":12,"data":"aGVsbG8="}"#.utf8))
                == .bytes(file: "p1", from: 0, size: 12, Data("hello".utf8)))
        #expect(
            text(.page(file: "d1", page: 2, width: 390))
                == #"{"file":"d1","page":2,"type":"page","width":390}"#)
        let marks = Tell(
            Data(
                ##"{"type":"marks","file":"d1","page":0,"width":390.0,"marks":[{"mark":"words","text":"Hi","x":1.5,"top":2.0,"height":14.0,"size":12.0,"weight":700.0,"line_size":12.0,"colour":"#000000ff"}]}"##
                    .utf8))
        guard case .marks("d1", 0, 390, let drawn, _) = marks else {
            Issue.record("the marks were not read")
            return
        }
        #expect(drawn.first?.text == "Hi" && drawn.first?.lineSize == 12 && drawn.first?.weight == 700)
        #expect(
            text(.rows(file: "t1", sheet: 0, from: 100, count: 100))
                == #"{"count":100,"file":"t1","from":100,"sheet":0,"type":"rows"}"#)
        let rows = Tell(
            Data(
                #"{"type":"rows","file":"t1","sheet":0,"from":1,"rows":[[{"text":"Morning Tide"},null,{"text":"46","align":"end"}]]}"#
                    .utf8))
        #expect(
            rows
                == .rows(
                    file: "t1", sheet: 0, from: 1,
                    [[
                        TableCell(text: "Morning Tide", align: nil, bold: nil), nil,
                        TableCell(text: "46", align: "end", bold: nil),
                    ]]))
        let folder = Tell(
            Data(#"{"type":"folder","name":"Drive","items":[{"id":"f1","name":"Work","kind":"folder"}]}"#.utf8))
        #expect(
            folder
                == .folder(
                    folder: nil, name: "Drive",
                    items: [Item(id: "f1", name: "Work", kind: "folder", size: nil)]))
        #expect(
            text(.watch(session: "s1", columns: 48, lines: 30))
                == #"{"columns":48,"lines":30,"session":"s1","type":"watch"}"#)
        #expect(
            text(.press(session: "s1", key: .interrupt))
                == #"{"key":"interrupt","session":"s1","type":"press"}"#)
        #expect(
            text(.scroll(session: "s1", lines: -3))
                == #"{"lines":-3,"session":"s1","type":"scroll"}"#)
        #expect(
            text(.pair(code: "c0de", name: "My phone"))
                == #"{"code":"c0de","name":"My phone","type":"pair"}"#)
    }

    @Test func theComputersSkinIsReadForBothLooks() throws {
        let message = ##"{"type":"look","light":{"accent":"#c2457a","needsYou":"#c2457a","finished":"#9a6d80","working":"#2a1624","idle":"#76626e"},"dark":{"accent":"#ff8fb1","needsYou":"#ff8fb1","finished":"#c9a0b0","working":"#f6e9f0","idle":"#a8909c"}}"##
        guard case .look(let looks) = Tell(Data(message.utf8)) else {
            Issue.record("the look is read")
            return
        }
        #expect(looks.light.accent == "#c2457a")
        #expect(looks.dark.needsYou == "#ff8fb1")
        #expect(looks.dark.idle == "#a8909c")
        // An older computer sends no more than these.
        #expect(looks.light.dress == nil)
        #expect(looks.art.isEmpty)
        // Half a look is no look.
        #expect(Tell(Data(##"{"type":"look","dark":{"accent":"#000000","needsYou":"#000000","finished":"#000000","working":"#000000","idle":"#000000"}}"##.utf8)) == nil)
    }

    @Test func aThemeIsReadWholeAndItsFilesAreAskedForOnce() throws {
        let message = ##"""
            {"type":"look","light":{"accent":"#a52f1f","needsYou":"#a52f1f","finished":"#5c6b45","working":"#201c17","idle":"#5f584c",
            "dress":{"colors":{"ground":"#f5eedeae","foreground":"#201c17ff"},"picture":{"picture":"da1","depth":"de9","worst":"#c9c2b3","scene":[0,0.5],"blur":{"level":2.6,"shrinks":1}},"heading":"face"}},
            "dark":{"accent":"#e8705b","needsYou":"#e8705b","finished":"#b7c49a","working":"#fffcf5","idle":"#d2cdc2",
            "dress":{"colors":{},"picture":{"picture":"419","depth":"de9","night":"da1","worst":"#595650","scene":[]},"heading":"face"}},
            "mode":"dark","moves":false,"shader":"5ade"}
            """##
        guard case .look(let looks) = Tell(Data(message.utf8)) else {
            Issue.record("the look is read")
            return
        }
        #expect(looks.light.dress?.colors["ground"] == "#f5eedeae")
        #expect(looks.light.dress?.picture?.scene == [0, 0.5])
        #expect(looks.light.dress?.picture?.blur == .init(level: 2.6, shrinks: 1))
        #expect(looks.dark.dress?.picture?.blur == nil, "a computer from before says nothing")
        #expect(looks.mode == "dark" && !looks.moves)
        // What is small comes first, and what both name comes once.
        #expect(looks.art == ["5ade", "face", "de9", "da1", "419"])
        // It is kept as it came, for the next time the app opens.
        #expect(try JSONDecoder().decode(Looks.self, from: JSONEncoder().encode(looks)) == looks)

        #expect(
            text(.art(name: "da1", from: 3, length: 9))
                == #"{"from":3,"length":9,"name":"da1","type":"art"}"#)
        #expect(
            Tell(Data(#"{"type":"art","name":"da1","from":3,"size":5,"data":"aGk="}"#.utf8))
                == .art(name: "da1", from: 3, size: 5, Data("hi".utf8)))
        #expect(Tell(Data(#"{"type":"no-art","name":"da1"}"#.utf8)) == .noArt(name: "da1"))
    }

    @Test func theSessionsTheComputerListsAreRead() throws {
        let message = ##"""
            {"type":"sessions","sessions":[{"id":"s1","name":"Build","folder":"Work","doing":"",
            "agent":"Claude Code","activity":"needs-you"}]}
            """##
        guard case .sessions(let listed) = Tell(Data(message.utf8)) else {
            Issue.record("not read as sessions")
            return
        }
        #expect(listed.first?.activity == .needsYou)
        #expect(listed.first?.agent == "Claude Code")
    }

    @Test func aScreenIsReadWithWhatItLeavesOut() throws {
        let message = ##"""
            {"type":"screen","session":"s1","screen":{"columns":48,"lines":30,"ink":"#eeeeee",
            "ground":"#111111","cursor":[3,7],"rows":[[{"column":0,"text":"ok","bold":true}],[]]}}
            """##
        guard case .screen("s1", let shown) = Tell(Data(message.utf8)) else {
            Issue.record("not read as a screen")
            return
        }
        #expect(shown.rows[0][0].text == "ok")
        #expect(shown.rows[0][0].bold == true)
        #expect(shown.rows[0][0].ink == nil)
        #expect(shown.rows[1].isEmpty)
        #expect(shown.cursor == [3, 7])
    }

    @Test func aRefusalIsReadAndANewerMessageIsSkipped() {
        let refused = Tell(Data(#"{"type":"refused","why":"wrong-code"}"#.utf8))
        #expect(refused == .refused(why: "wrong-code"))
        let out = Tell(Data(#"{"type":"refused","why":"taken-out","when":1766500000000}"#.utf8))
        #expect(out == .refused(why: "taken-out", when: 1_766_500_000_000))
        #expect(Tell(Data(#"{"type":"something-newer"}"#.utf8)) == nil)
        #expect(Tell(Data("not json".utf8)) == nil)
    }

    @Test func changesAreAskedForAndTheirAnswersRead() {
        let at = CellAt(sheet: 0, row: 4, column: 1)
        #expect(
            text(.setCell(file: "t1", at: at, text: "53"))
                == #"{"column":1,"file":"t1","row":4,"sheet":0,"text":"53","type":"set-cell"}"#)
        #expect(
            text(.cell(file: "t1", at: at))
                == #"{"column":1,"file":"t1","row":4,"sheet":0,"type":"cell"}"#)
        #expect(
            text(.setRun(file: "d1", run: "7-9:word/document.xml", text: "Ada"))
                == #"{"file":"d1","run":"7-9:word\/document.xml","text":"Ada","type":"set-run"}"#)
        #expect(
            text(.setField(file: "d1", page: 0, field: 2, text: nil, checked: true))
                == #"{"checked":true,"field":2,"file":"d1","page":0,"type":"set-field"}"#)
        #expect(
            text(.turn(file: "i1", clockwise: true))
                == #"{"clockwise":true,"file":"i1","type":"turn"}"#)
        let stamp = Stamp(size: 5, changed: 1700)
        #expect(
            text(.write(file: "p1", from: 0, data: Data("hi".utf8), last: true, was: stamp))
                == #"{"data":"aGk=","file":"p1","from":0,"last":true,"type":"write","was":{"changed":1700,"size":5}}"#
        )

        func told(_ message: String) -> Tell? { Tell(Data(message.utf8)) }
        #expect(
            told(#"{"type":"welcome","host":"Mac","version":"1.6.0","can":["write","change"]}"#)
                == .welcome(host: "Mac", can: ["write", "change"]))
        #expect(told(#"{"type":"welcome","host":"Mac"}"#) == .welcome(host: "Mac", can: []))
        #expect(
            told(#"{"type":"cell","file":"t1","sheet":0,"row":4,"column":1,"text":"46"}"#)
                == .cell(file: "t1", at: at, text: "46", why: nil))
        #expect(
            told(#"{"type":"cell","file":"t1","sheet":0,"row":4,"column":1,"why":"formula-cell"}"#)
                == .cell(file: "t1", at: at, text: nil, why: "formula-cell"))
        #expect(
            told(#"{"type":"run","file":"d1","run":"7-9:part","text":"Ada"}"#)
                == .run(file: "d1", run: "7-9:part", text: "Ada"))
        #expect(
            told(#"{"type":"held","file":"s1","text":"Title: Low\n","labelled":true}"#)
                == .held(file: "s1", text: "Title: Low\n", labelled: true))
        #expect(told(#"{"type":"changed","file":"t1"}"#) == .changed(file: "t1"))
        #expect(
            told(#"{"type":"unchanged","file":"t1","why":"formula"}"#)
                == .unchanged(file: "t1", why: "formula"))
        #expect(
            told(#"{"type":"written","file":"p1","size":2,"changed":1800}"#)
                == .written(file: "p1", Stamp(size: 2, changed: 1800)))
        #expect(
            told(#"{"type":"kept","file":"p1","size":9,"changed":1900}"#)
                == .kept(file: "p1", Stamp(size: 9, changed: 1900)))
        let marks = told(
            ##"{"type":"marks","file":"d1","page":0,"width":390.0,"marks":[{"mark":"words","text":"Hi","x":1,"top":2,"height":14,"size":12,"weight":400,"line_size":12,"colour":"#000000ff","run":"7-9:part"}],"fields":[{"field":0,"frame":[1,2,3,4],"checked":false},{"field":1,"frame":[5,6,7,8],"text":"Ada","size":11}]}"##
        )
        guard case .marks("d1", 0, 390, let drawn, let fields) = marks else {
            Issue.record("the marks were not read")
            return
        }
        #expect(drawn.first?.run == "7-9:part")
        #expect(fields.map(\.field) == [0, 1])
        #expect(fields[0].checked == false && fields[1].text == "Ada" && fields[1].size == 11)
    }

    @Test func whatAFileSaysOfItselfIsReadAsLabelledLinesAndWrittenBackALineAtATime() throws {
        let text = "Title: Old Title\r\nArtist: Someone\r\nAlbum:\r\nYear: 10:15\r\n"
        var details = try #require(Detail.details(of: text))
        #expect(details.map(\.label) == ["Title", "Artist", "Album", "Year"])
        #expect(details.map(\.value) == ["Old Title", "Someone", "", "10:15"])
        // Nothing typed is nothing changed, a bare label included.
        #expect(Detail.text(text, saying: details) == text)
        details[0].value = "New"
        details[2].value = "Low"
        #expect(
            Detail.text(text, saying: details)
                == "Title: New\r\nArtist: Someone\r\nAlbum: Low\r\nYear: 10:15\r\n")
        #expect(Detail.details(of: "just words\n") == nil)
        #expect(Detail.details(of: "") == nil)
    }

    @Test func aLivePagesRequestsAreAskedAndItsAnswersRead() throws {
        #expect(text(.live(file: "f1")) == #"{"file":"f1","type":"live"}"#)
        #expect(
            text(.fetch(live: "l1", request: 3, url: "nr://files/a.html", range: nil))
                == #"{"live":"l1","request":3,"type":"fetch","url":"nr:\/\/files\/a.html"}"#)
        #expect(
            text(.fetch(live: "l1", request: 4, url: "nr://files/b.mp4", range: "bytes=0-1"))
                == #"{"live":"l1","range":"bytes=0-1","request":4,"type":"fetch","url":"nr:\/\/files\/b.mp4"}"#)
        #expect(
            text(.fetchMore(live: "l1", request: 4, from: 1_048_576))
                == #"{"from":1048576,"live":"l1","request":4,"type":"fetch-more"}"#)
        #expect(text(.closeLive(live: "l1")) == #"{"live":"l1","type":"close-live"}"#)
        #expect(text(.folders([""])) == #"{"folders":[""],"type":"folders"}"#)
        let made = text(.write(file: "/d/A.json", from: 0, data: Data(), last: true, was: nil, isNew: true))
        #expect(made.contains(#""new":true"#))

        // What a folder holds comes in parts, cut anywhere.
        let parts = [
            "i65WykvMTVWyUlDSK8jIz0vVLUlMKtbLKs7PU9JRUCrOrALJmRgB2ckZiXnpq",
            "SlArqG5mZmpARTU6iggzAhJLM4uBmlMy89JSS0CCpUUlaYiDDJAMcegNhYA",
        ]
        let told = Tell(
            Data(#"{"type":"listing","folder":"","at":"/d","data":"\#(parts[0])","more":true}"#.utf8))
        #expect(told == .listing(folder: "", at: "/d", part: parts[0], more: true))
        let list = try #require(Listed.all(in: parts.joined()))
        #expect(list.map(\.name) == [".phone-tabs.json", "Tasks"])
        #expect(list.map(\.stamp) == [Stamp(size: 42, changed: 1_766_500_000_000), nil])
        #expect(Listed.all(in: parts[0] + "!") == nil)

        let opened = Tell(
            Data(
                #"{"type":"live","file":"f1","live":"l1","entry":"nr://files/Apps.html","scripts":["a()","b()"],"rules":{"name":"no-network-1","list":"[]"},"schemes":["nr","about"],"web":{"video":true,"sound":false,"windows":false,"fullscreen":false,"airplay":false},"told":"c()"}"#
                    .utf8))
        guard case .live(let file, let page) = try #require(opened) else {
            Issue.record("not a live page")
            return
        }
        #expect(file == "f1")
        #expect(page.live == "l1")
        #expect(page.entry == "nr://files/Apps.html")
        #expect(page.scripts == ["a()", "b()"])
        #expect(page.rules == LivePage.Rules(name: "no-network-1", list: "[]"))
        #expect(page.schemes == ["nr", "about"])
        #expect(page.web.video && !page.web.sound && !page.web.airplay)
        #expect(page.told == "c()")

        #expect(Tell(Data(#"{"type":"no-live","file":"f2"}"#.utf8)) == .noLive(file: "f2"))

        // How the computer's Home is, with what only another computer shows of it passed over.
        let home = #"{"type":"drive-look","widgets":{"hidden":true,"space":8,"pages":[{"path":"/d/To do.html","cells":{"x":32,"y":0,"width":16,"height":32,"page":1},"background":"glass"}]},"icons":{"items":{}}}"#
        let pinned = PinnedPage(path: "/d/To do.html", cells: .init(page: 1, x: 32, y: 0, width: 16, height: 32), background: "glass")
        #expect(Tell(Data(home.utf8)) == .home([pinned]))
        // Northroom 1.16.0 on Windows, and a name on a Mac that has a `\\` of its own.
        for (said, path) in [(#"C:\\d\\To do.html"#, "C:/d/To do.html"), (#"/d/To \\ do.html"#, #"/d/To \ do.html"#)] {
            let told = home.replacingOccurrences(of: "/d/To do.html", with: said)
            var there = pinned
            there.path = path
            #expect(Tell(Data(told.utf8)) == .home([there]))
        }
        #expect(
            Tell(
                Data(
                    #"{"type":"fetched","live":"l1","request":3,"status":200,"headers":{"Content-Type":"text/html"},"from":0,"size":3,"data":"YQ=="}"#
                        .utf8))
                == .fetched(
                    live: "l1",
                    Fetched(
                        request: 3, status: 200, headers: ["Content-Type": "text/html"], from: 0, size: 3,
                        data: Data("a".utf8))))
        #expect(
            Tell(Data(#"{"type":"fetched","live":"l1","request":3,"from":1,"size":3,"data":"YmM="}"#.utf8))
                == .fetched(live: "l1", Fetched(request: 3, status: nil, from: 1, size: 3, data: Data("bc".utf8))))
        #expect(
            Tell(Data(#"{"type":"live-changed","live":"l1","reload":true}"#.utf8))
                == .liveChanged(live: "l1", reload: true))
    }

    @Test func aSessionsHistoryIsAskedForAWindowAtATime() {
        #expect(
            text(.history(session: "s1", count: 40))
                == #"{"count":40,"session":"s1","type":"history"}"#)
        #expect(
            text(.history(session: "s1", before: 12, count: 40))
                == #"{"before":12,"count":40,"session":"s1","type":"history"}"#)
        #expect(
            text(.history(session: "s1", from: 51, count: 40))
                == #"{"count":40,"from":51,"session":"s1","type":"history"}"#)
    }

    @Test func theConversationOnScreenIsHeardUntilNoneIs() {
        #expect(
            text(.hear(session: "s1", from: 51, count: 40))
                == #"{"count":40,"from":51,"session":"s1","type":"hear"}"#)
        #expect(text(.hear(session: nil)) == #"{"type":"hear"}"#)
    }

    @Test func aCallIsAskedForAndEndedByItsToken() {
        #expect(
            text(.call(token: "k", session: "s1", conversation: "c1", offer: "v=0"))
                == #"{"conversation":"c1","offer":"v=0","session":"s1","token":"k","type":"call"}"#)
        #expect(
            text(.hangUp(token: "k", session: "s1", conversation: "c1"))
                == #"{"conversation":"c1","session":"s1","token":"k","type":"hang-up"}"#)
    }

    @Test func howAnAgentsVoiceStandsComesWithItsHistory() throws {
        let told = Data(
            (#"{"type":"history","session":"s1","conversation":"c1","from":0,"total":0,"parts":[],"#
                + #""voice":{"offers":true,"call":{"id":"k","answer":"v=0","over":""}}}"#).utf8)
        guard case .history(_, _, _, _, _, let voice) = try #require(Tell(told)) else {
            Issue.record("not history")
            return
        }
        #expect(voice?.offers == true)
        #expect(voice?.call?.id == "k" && voice?.call?.answer == "v=0" && voice?.call?.over == "")
    }

    @Test func aSessionsHistoryIsReadAsItsParts() throws {
        let told = Data(
            (#"{"type":"history","session":"s1","conversation":"c1","from":1,"total":3,"parts":["#
                + #"{"part":"did","steps":["Read money.db"]},{"part":"said","text":"Sorted 41."},"#
                + #"{"part":"sang","verse":2}]}"#).utf8)
        #expect(
            Tell(told)
                == .history(
                    session: "s1", conversation: "c1", from: 1, total: 3,
                    [
                        Part(part: "did", steps: ["Read money.db"]),
                        Part(part: "said", text: "Sorted 41."),
                        Part(part: "sang"),
                    ]))
        #expect(
            Tell(Data(#"{"type":"no-history","session":"s1"}"#.utf8)) == .noHistory(session: "s1"))
    }

    @Test func theAgentsAnAgentStartedAreReadAsARowEach() throws {
        let told = Data(
            (#"{"type":"history","session":"s1","conversation":"c1","from":0,"total":1,"parts":["#
                + #"{"part":"agents","agents":[{"id":"a","title":"Read the log","#
                + #""about":"general-purpose","state":"working","steps":4,"last":"Read app.log","#
                + #""files":0,"stops":true,"began":1766000000000}]}]}"#).utf8)
        #expect(
            Tell(told)
                == .history(
                    session: "s1", conversation: "c1", from: 0, total: 1,
                    [
                        Part(
                            part: "agents",
                            agents: [
                                Sub(
                                    id: "a", title: "Read the log", about: "general-purpose",
                                    state: "working", steps: 4, last: "Read app.log",
                                    began: 1_766_000_000_000)
                            ])
                    ]))
    }

    @Test func windowsOfAHistoryJoinIntoOneConversation() {
        func parts(_ numbers: ClosedRange<Int>) -> [Part] {
            numbers.map { Part(part: "said", text: String($0)) }
        }
        var said = Conversation(conversation: "c1", from: 6, total: 10, parts: parts(6...9))
        // The last part again, grown, and what came since.
        said.take(
            conversation: "c1", from: 9, total: 12,
            parts: [Part(part: "said", text: "9 and more")] + parts(10...11))
        #expect(said.from == 6)
        #expect(said.total == 12)
        #expect(said.parts.map(\.text) == ["6", "7", "8", "9 and more", "10", "11"])
        // The ones before.
        said.take(conversation: "c1", from: 2, total: 12, parts: parts(2...5))
        #expect(said.from == 2)
        #expect(said.parts.count == 10)
        #expect(said.parts.first?.text == "2")
        // Nothing new.
        said.take(conversation: "c1", from: 11, total: 12, parts: parts(11...11))
        #expect(said.parts.count == 10)
        // A window that does not meet what is here, another conversation, and a history that
        // is shorter than what is here each take the place of everything.
        said.take(conversation: "c1", from: 40, total: 50, parts: parts(40...49))
        #expect((said.from, said.parts.count) == (40, 10))
        said.take(conversation: "c2", from: 0, total: 1, parts: parts(0...0))
        #expect((said.conversation, said.end) == ("c2", 1))
        said = Conversation(conversation: "c1", from: 6, total: 10, parts: parts(6...9))
        said.take(conversation: "c1", from: 0, total: 2, parts: parts(0...1))
        #expect((said.from, said.parts.count, said.total) == (0, 2, 2))
    }

    /// The computer ends a link that sends a message longer than it takes, so a request that big
    /// (a database write of megabytes, a very long address) is refused here and the link stays.
    @Test func aMessageLongerThanTheComputerTakesIsNotSent() throws {
        let most = Int(Link.mostMessageBytes)
        let framed = try Link.framed(Data(repeating: 7, count: most))
        #expect(framed.count == most + 4)
        #expect(Array(framed.prefix(4)) == [0x00, 0x40, 0x00, 0x00])
        #expect(throws: LinkError.tooLong) { try Link.framed(Data(count: most + 1)) }
        let hello = try Link.framed(Ask.hello.encoded())
        #expect(Array(hello.prefix(4)) == [0, 0, 0, UInt8(Ask.hello.encoded().count)])
    }

    /// A page is typed in as the blocks the computer reads it into, by steps it makes itself.
    @Test func aPagesBlocksAndStepsAreTheJSONTheComputerReadsAndWrites() throws {
        let edit = Ask.editBlocks(
            file: "f1", batch: 2,
            steps: [
                .type(block: "a1", cell: BlockCell(row: 1, column: 0), from: 0, to: 2, text: "x"),
                .split(block: "a1", from: 1, to: 1, new: "n1"), .indent(block: "a1", out: true),
                .undo,
            ])
        let sent = try #require(
            JSONSerialization.jsonObject(with: edit.encoded()) as? [String: Any])
        #expect(sent["type"] as? String == "edit-blocks")
        #expect(sent["batch"] as? Int == 2)
        let steps = try #require(sent["steps"] as? [[String: Any]])
        #expect(steps[0]["cell"] as? [Int] == [1, 0])
        #expect(steps[1]["new"] as? String == "n1")
        #expect(steps[2]["out"] as? Bool == true)
        #expect(steps[3]["do"] as? String == "undo")
        #expect(text(.blocks(file: "f1", revision: 3)) == #"{"file":"f1","revision":3,"type":"blocks"}"#)
        #expect(text(.closeBlocks(file: "f1")) == #"{"file":"f1","type":"close-blocks"}"#)
        #expect(
            Tell(Data(#"{"type":"blocks-changed","file":"f1"}"#.utf8)) == .blocksChanged(file: "f1"))
        let told = Data(
            #"{"type":"blocks","file":"f1","revision":4,"title":"Plan","titled":true,"blocks":[{"id":"a1","kind":"todo","indent":1,"checked":true,"text":"Done it","marks":[{"from":0,"to":4,"bold":true}]},{"id":"b2","kind":"table","rows":[[{"text":"Item"}]]},{"id":"c3","kind":"sketch"}],"batch":2,"landing":{"block":"a1","at":4},"undo":true,"redo":false}"#
                .utf8)
        guard case .blocks("f1", let page)? = Tell(told) else {
            Issue.record("a page's blocks")
            return
        }
        #expect(page.revision == 4 && page.titled && page.batch == 2 && page.undo && !page.redo)
        let blocks = try #require(page.blocks)
        #expect(blocks[0].kind == .todo && blocks[0].indent == 1 && blocks[0].checked == true)
        let done = Words(text: "Done it", marks: [WordMark(from: 0, to: 4, bold: true)])
        #expect(blocks[0].words == done)
        #expect(blocks[1].rows?[0][0].text == "Item")
        #expect(blocks[2].kind == .unknown)
        #expect(page.landing == Landed(block: "a1", at: 4))
        #expect(Tell(Data(#"{"type":"no-blocks","file":"f1"}"#.utf8)) == .noBlocks(file: "f1"))
    }
}
