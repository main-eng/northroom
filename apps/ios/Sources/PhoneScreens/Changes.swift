import Foundation
import PhoneLink

/// What is being typed over: a cell of a table, a run of a document's text or a field of a PDF's
/// form. The computer makes the change (ADR-0015), so this device reads none of the formats.
public struct Typing: Equatable, Sendable {
    public enum Target: Hashable, Sendable {
        case cell(CellAt)
        case run(String)
        case field(page: Int, field: Int)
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

/// A change a file took here, kept to take it back, as many steps back as were made.
public enum Made: Equatable, Sendable {
    case typed(Typing.Target, before: String)
    case ticked(page: Int, field: Int, before: Bool)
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
        case .field: typing = nil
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
        let file = typed.file
        pending[file] = (.typed(typed.target, before: before), false)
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
        }
    }

    /// Ticks or clears a check box of a PDF's form.
    public func tick(_ field: FormField, on page: Int, of file: String) {
        guard canChange, pending[file] == nil, let checked = field.checked else { return }
        let made = Made.ticked(page: page, field: field.field, before: checked)
        pending[file] = (made, false)
        send(
            .setField(file: file, page: page, field: field.field, text: nil, checked: !checked))
    }

    /// Takes back the last change `file` took here that is not taken back yet, by setting what was
    /// there: there is no message to undo. A page's changes are the computer's to take back.
    public func takeBack(in file: String) {
        if let page = typedPages[file] {
            page.undo()
            stepped(in: file)
            return
        }
        guard pending[file] == nil, let last = madeHere[file]?.popLast() else { return }
        pending[file] = (last, true)
        switch last {
        case .typed(let target, let before): send(Phone.ask(target, in: file, saying: before))
        case .ticked(let page, let field, let before):
            send(.setField(file: file, page: page, field: field, text: nil, checked: before))
        }
    }

    /// Whether `file` took a change here that can be taken back.
    public func canTakeBack(in file: String) -> Bool {
        typedPages[file]?.canUndo ?? !(madeHere[file] ?? []).isEmpty
    }

    /// Lets go of what is known of changing `file`.
    public func discardChanges(of file: String) {
        if typing?.file == file { typing = nil }
        madeHere[file] = nil
        pending[file] = nil
        notMade[file] = nil
        // A save on its way is let finish, with what was typed after it.
        guard saves[file] != .saving, saves[file] == .kept || !typedIn.contains(file) else { return }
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

    /// Writes `text`, typed in this device's `copy` of `item`'s file, as the whole of it, unless
    /// someone else has written the file since the copy was read. `saves` follows it.
    public func save(_ text: String, typedIn copy: URL, of item: Item) {
        typedIn.remove(item.id)
        // Another copy has taken its place: the person had the file read again.
        if let now = fetches[item.id], now != .ready(copy) { return }
        save(Data(text.utf8), as: item.id, was: stamps[item.id])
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
        typedIn.remove(item.id)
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
        if let (made, back) = pending.removeValue(forKey: file), !back {
            madeHere[file, default: []].append(made)
        }
        if typing?.file == file { typing = nil }
        refresh(file)
    }

    private func unchanged(_ file: String, why: String) {
        // A change taken back that the file no longer takes is let go: the file is not as it
        // left it.
        pending[file] = nil
        if var typed = typing, typed.file == file, typed.sending {
            typed.sending = false
            typed.refused = Phone.words(for: why)
            typing = typed
        } else {
            notMade[file] = Phone.words(for: why)
        }
    }

    /// Asks again for everything shown of `file`, which has changed.
    func refresh(_ file: String) {
        if tabled[file] != nil {
            send(.table(file: file))
            for (key, windows) in rowsAsked where key.file == file {
                for from in windows {
                    send(.rows(file: file, sheet: key.sheet, from: from, count: Phone.rowsAsked))
                }
            }
        }
        if case .pages = paged[file] {
            send(.pages(file: file))
            pictures = pictures.filter { $0.key.file != file }
            arrivingPictures = arrivingPictures.filter { $0.key.file != file }
            for (key, width) in pageWidths where key.file == file {
                send(.page(file: file, page: key.page, width: width))
            }
        }
    }
}
