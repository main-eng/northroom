import Foundation
import PhoneLink

/// What is being typed over: a cell of a table, a run of a document's text, a field of a PDF's
/// form, or the text a file holds about itself. The computer makes the change (ADR-0015), so
/// this device reads none of the formats.
public struct Typing: Equatable, Sendable {
    public enum Target: Hashable, Sendable {
        case cell(CellAt)
        case run(String)
        case field(page: Int, field: Int)
        /// The text the file holds though it is not text, all of it.
        case held
    }

    public var file: String
    public var target: Target
    /// What it says as it is typed over; `nil` until the computer has said.
    public var before: String?
    /// Why the file did not take what was typed, in words.
    public var refused: String?
    /// Whether what was typed is on its way to the computer.
    public var sending = false
}

/// A change a file took here, kept to take it back and to make it again, as many steps back
/// as were made, as the computer's views undo and redo.
public enum Made: Equatable, Sendable {
    case typed(Typing.Target, before: String, after: String)
    case ticked(page: Int, field: Int, before: Bool)
    case turned(clockwise: Bool)

    /// Whether the change moved what a picture or a film shows, so its file is brought again.
    var turns: Bool {
        if case .turned = self { true } else { false }
    }
}

/// Which way a change on its way goes: made, taken back, or made again after it was taken back.
enum Way {
    case making, takingBack, makingAgain
}

/// The text a file holds though it is not text.
public enum HeldText: Equatable, Sendable {
    /// `labelled` text is lines of a label, a colon and a value, a fact of the file a line.
    case text(String, labelled: Bool)
    case none
}

/// How a save of a text file typed in here went.
public enum Save: Equatable, Sendable {
    case saving, saved
    /// The file was written by someone else since it was read: it is kept as they left it.
    case kept
    case failed
}

extension Phone {
    /// Whether the computer makes changes this device asks for.
    public var canChange: Bool { can.contains("change") }
    /// Whether the computer takes a file this device writes.
    public var canWrite: Bool { can.contains("write") }

    /// Why a file did not take a change, in words.
    static func words(for why: String) -> String {
        switch why {
        case "formula":
            "A formula that uses this cell can't be worked out here, so the cell can't change."
        case "formula-cell": "A formula works this cell out, so it can't be typed over."
        case "same-length": "This file keeps text the same length. Type the same number of characters."
        case "no-room": "The file has room only for a title as long as the one it had."
        case "too-large": "This file is too large to change here."
        case Phone.tooLong: "This is too long to send to the computer at once."
        default: "The file can't hold this here."
        }
    }

    // MARK: Typing over

    /// Starts typing over `target` of `file`. `before` is what it says when this device
    /// already knows; otherwise the computer is asked.
    public func type(over target: Typing.Target, in file: String, saying before: String? = nil) {
        guard canChange, typing?.sending != true else { return }
        typing = Typing(file: file, target: target, before: before)
        guard before == nil else { return }
        switch target {
        case .cell(let at): send(.cell(file: file, at: at))
        case .run(let run): send(.run(file: file, run: run))
        case .field, .held: typing = nil
        }
    }

    /// Leaves what is being typed over as it was.
    public func stopTyping() {
        typing = nil
    }

    /// Makes what is being typed over say `text`. Text that changes nothing ends the typing.
    public func commit(_ text: String) {
        guard var typed = typing, let before = typed.before, !typed.sending else { return }
        guard text != before else {
            typing = nil
            return
        }
        typed.sending = true
        typed.refused = nil
        typing = typed
        pending[typed.file] = (.typed(typed.target, before: before, after: text), .making)
        let file = typed.file
        send(Phone.ask(typed.target, in: file, saying: text)) { [weak self] why in
            // Without a link, `resumeChanges` lets it go once there is one, to be sent again.
            if why == .tooLong { self?.unchanged(file, why: Phone.tooLong) }
        }
    }

    /// Why a change was not made when it is too long to send: said here, as the computer says
    /// its own (`unchanged`).
    static let tooLong = "too-long"

    private static func ask(_ target: Typing.Target, in file: String, saying text: String) -> Ask {
        switch target {
        case .cell(let at): .setCell(file: file, at: at, text: text)
        case .run(let run): .setRun(file: file, run: run, text: text)
        case .field(let page, let field):
            .setField(file: file, page: page, field: field, text: text, checked: nil)
        case .held: .setHeld(file: file, text: text)
        }
    }

    /// Ticks or clears a check box of a PDF's form.
    public func tick(_ field: FormField, on page: Int, of file: String) {
        guard canChange, pending[file] == nil, let checked = field.checked else { return }
        let made = Made.ticked(page: page, field: field.field, before: checked)
        pending[file] = (made, .making)
        send(Phone.ask(made, in: file, back: false))
    }

    /// Turns a picture or a film a quarter turn, clockwise (Rotate Right) or not (Rotate Left).
    public func turn(_ file: String, clockwise: Bool = true) {
        guard canChange, pending[file] == nil else { return }
        pending[file] = (.turned(clockwise: clockwise), .making)
        send(.turn(file: file, clockwise: clockwise))
    }

    /// Takes back the last change `file` took here that is not taken back yet.
    public func takeBack(in file: String) {
        guard pending[file] == nil, let last = madeHere[file]?.popLast() else { return }
        pending[file] = (last, .takingBack)
        send(Phone.ask(last, in: file, back: true))
    }

    /// Makes again the last change taken back in `file`.
    public func makeAgain(in file: String) {
        guard pending[file] == nil, let last = takenBack[file]?.popLast() else { return }
        pending[file] = (last, .makingAgain)
        send(Phone.ask(last, in: file, back: false))
    }

    /// What asks the computer to make `made` again, or with `back` to take it back: by setting
    /// what was there, as there is no message to undo.
    private static func ask(_ made: Made, in file: String, back: Bool) -> Ask {
        switch made {
        case .typed(let target, let before, let after):
            Phone.ask(target, in: file, saying: back ? before : after)
        case .ticked(let page, let field, let before):
            .setField(
                file: file, page: page, field: field, text: nil, checked: back ? before : !before)
        case .turned(let clockwise): .turn(file: file, clockwise: back != clockwise)
        }
    }

    /// Whether `file` took a change here that can be taken back.
    public func canTakeBack(in file: String) -> Bool {
        !(madeHere[file] ?? []).isEmpty
    }

    /// Whether a change taken back in `file` can be made again.
    public func canMakeAgain(in file: String) -> Bool {
        !(takenBack[file] ?? []).isEmpty
    }

    /// Whether the computer says which files show as their source.
    public var showsSources: Bool { can.contains("source") }

    /// Asks whether `file` is text with a view of its own. `sources` gains the answer.
    public func askSource(of file: String) {
        guard showsSources else { return }
        send(.source(file: file))
    }

    /// Asks for the text `file` holds though it is not text. `held` gains the answer.
    public func askHeld(of file: String) {
        guard canChange else { return }
        send(.held(file: file))
    }

    /// Lets go of what is known of changing `file`.
    public func discardChanges(of file: String) {
        if typing?.file == file { typing = nil }
        held[file] = nil
        sources[file] = nil
        madeHere[file] = nil
        takenBack[file] = nil
        pending[file] = nil
        fetched[file] = nil
        // A save on its way is let finish, with what was typed after it.
        guard saves[file] != .saving else { return }
        saves[file] = nil
        unsaved[file] = nil
        stamps[file] = nil
        saving[file] = nil
    }

    /// The link is open again: what was on its way when the last one ended is asked again or
    /// let go.
    func resumeChanges() {
        pending = [:]
        if typing?.sending == true { typing?.sending = false }
        for (file, save) in saves where save == .saving {
            guard let data = unsaved.removeValue(forKey: file) ?? saving[file] else {
                saves[file] = nil
                continue
            }
            write(
                data, to: file, was: stamps[file],
                isNew: file == tabsFollowed.file && stamps[file] == nil)
        }
    }

    // MARK: Saving text

    /// The most bytes one `write` carries.
    private static let writeBytes = 1024 * 1024

    /// Writes `text` as the whole of `item`'s file, unless someone else has written the file
    /// since this device read it. `saves` follows it.
    public func save(_ text: String, of item: Item) {
        save(Data(text.utf8), as: item.id, was: stamps[item.id] ?? item.stamp)
    }

    /// Writes `data` as the whole of `file`, which was as `was` says, or was not there (`isNew`).
    func save(_ data: Data, as file: String, was: Stamp?, isNew: Bool = false) {
        guard canWrite else { return }
        if saves[file] == .saving {
            // One save at a time: this one goes when the one on its way is answered.
            unsaved[file] = data
            return
        }
        write(data, to: file, was: was, isNew: isNew)
    }

    private func write(_ data: Data, to file: String, was: Stamp?, isNew: Bool = false) {
        saves[file] = .saving
        saving[file] = data
        var from = 0
        repeat {
            let piece = data.subdata(in: from..<min(from + Phone.writeBytes, data.count))
            let last = from + piece.count >= data.count
            send(
                .write(
                    file: file, from: from, data: piece, last: last, was: last ? was : nil,
                    isNew: last && isNew))
            from += piece.count
        } while from < data.count
    }

    /// Brings `item`'s file here again as the computer has it now, after a save it did not take.
    public func reload(_ item: Item) {
        saves[item.id] = nil
        unsaved[item.id] = nil
        saving[item.id] = nil
        fetch(item)
    }

    /// The file could not be written.
    func notSaved(_ file: String) {
        unsaved[file] = nil
        saving[file] = nil
        saves[file] = .failed
        if file == tabsFollowed.file { wroteTabs(nil) }
    }

    // MARK: What the computer answers

    func takeChange(_ tell: Tell) {
        switch tell {
        case .cell(let file, let at, let text, let why):
            said(text, why: why, of: .cell(at), in: file)
        case .run(let file, let run, let text): said(text, why: nil, of: .run(run), in: file)
        case .held(let file, let text, let labelled):
            held[file] = text.map { .text($0, labelled: labelled) } ?? HeldText.none
        case .changed(let file): changed(file)
        case .unchanged(let file, let why): unchanged(file, why: why)
        case .written(let file, let stamp):
            stamps[file] = stamp
            if let next = unsaved.removeValue(forKey: file) {
                write(next, to: file, was: stamp)
            } else {
                // ShareLink exports this temporary copy. Keep it in step with
                // the bytes the computer actually accepted.
                if let bytes = saving[file], case .ready(let url) = fetches[file] {
                    try? bytes.write(to: url, options: .atomic)
                }
                saves[file] = .saved
                saving[file] = nil
                saved(colouredFile: file)
            }
            if file == tabsFollowed.file { wroteTabs(stamp) }
        case .kept(let file, let stamp):
            stamps[file] = stamp
            unsaved[file] = nil
            saving[file] = nil
            saves[file] = .kept
            if file == tabsFollowed.file { wroteTabs(stamp) }
        default: break
        }
    }

    /// The computer said what `target` of `file` is typed over, or that it takes no change.
    private func said(_ text: String?, why: String?, of target: Typing.Target, in file: String) {
        guard var typed = typing, typed.file == file, typed.target == target, typed.before == nil
        else { return }
        typed.before = text
        if text == nil { typed.refused = Phone.words(for: why ?? "value") }
        typing = typed
    }

    private func changed(_ file: String) {
        let change = pending.removeValue(forKey: file)
        if let (made, way) = change {
            switch way {
            case .making:
                madeHere[file, default: []].append(made)
                takenBack[file] = nil
            case .takingBack: takenBack[file, default: []].append(made)
            case .makingAgain: madeHere[file, default: []].append(made)
            }
        }
        if typing?.file == file { typing = nil }
        refresh(file, turned: change?.made.turns ?? false)
    }

    private func unchanged(_ file: String, why: String) {
        // A change taken back or made again that the file no longer takes is let go: the file
        // is not as it left it.
        pending[file] = nil
        if var typed = typing, typed.file == file, typed.sending {
            typed.sending = false
            typed.refused = Phone.words(for: why)
            typing = typed
        } else {
            notice = Phone.words(for: why)
        }
    }

    /// Asks again for everything shown of `file`, which changed where this device shows it in
    /// another way (its source).
    public func showAgain(_ file: String) {
        refresh(file, turned: false)
    }

    /// Asks again for everything shown of `file`, which has changed. A file shown from this
    /// device's copy is brought again only when it was `turned`: what a sound says of itself
    /// is not what it plays.
    private func refresh(_ file: String, turned: Bool) {
        if tabled[file] != nil {
            send(.table(file: file))
            for (key, windows) in rowsAsked where key.file == file {
                for from in windows {
                    send(.rows(file: file, sheet: key.sheet, from: from, count: Phone.rowsAsked))
                }
            }
        }
        if case .pages = paged[file] {
            // A turned picture's page is as tall as it was wide.
            send(.pages(file: file))
            pictures = pictures.filter { $0.key.file != file }
            arrivingPictures = arrivingPictures.filter { $0.key.file != file }
            for (key, width) in pageWidths where key.file == file {
                send(.page(file: file, page: key.page, width: width))
            }
        }
        if held[file] != nil { send(.held(file: file)) }
        if turned, fetches[file] != nil, let item = fetched[file] { fetch(item) }
    }
}
