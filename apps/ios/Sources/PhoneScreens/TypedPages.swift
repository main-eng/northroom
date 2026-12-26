import Foundation
import PhoneLink

/// Pages (Markdown) typed in as they are laid out (`PageModel`): what goes to the computer and
/// when, and what it answers.
extension Phone {
    /// Whether the computer reads a page into blocks to type in where they are laid out; one
    /// from before has a page typed in as it is written.
    public var typesPages: Bool { can.contains("blocks") }

    /// Whether the computer says when a page open here changed. One from before that is asked again
    /// and again.
    var tellsOfPages: Bool { can.contains("blocks-changed") }

    /// How often such a computer is asked whether an open page changed.
    static let pageLook: Duration = .seconds(2)

    /// The page `file`, asked for when it is not open here yet.
    public func openTypedPage(_ file: String) -> PageModel {
        if let page = typedPages[file] {
            page.closing = false
            return page
        }
        let page = PageModel(file: file)
        typedPages[file] = page
        send(.blocks(file: file, grounds: pageGrounds))
        return page
    }

    /// A step was taken in `file`: a step that changes the page's shape goes at once, typing
    /// once it pauses.
    public func stepped(in file: String) {
        guard let page = typedPages[file] else { return }
        pagePauses.removeValue(forKey: file)?.cancel()
        if page.hasBatch(paused: false) {
            sendBatches(of: file, paused: false)
            return
        }
        pagePauses[file] = Task { [weak self] in
            try? await Task.sleep(for: PageModel.pause)
            guard !Task.isCancelled else { return }
            self?.pagePauses[file] = nil
            self?.sendBatches(of: file, paused: true)
        }
    }

    /// Sends what is waiting in `file` that is due.
    func sendBatches(of file: String, paused: Bool) {
        // A refusal or a lost connection must never let a later batch skip an earlier one.
        guard let page = typedPages[file], page.unanswered().isEmpty,
            page.hasBatch(paused: paused), let (batch, steps) = page.nextBatch()
        else { return }
        sendPageEdit(file, batch, steps)
    }

    private func sendPageEdit(_ file: String, _ batch: Int, _ steps: [BlockStep]) {
        send(.editBlocks(file: file, batch: batch, steps: steps)) { [weak self] reason in
            if reason == .tooLong { self?.refusedBlocks(file) }
        }
    }

    /// Asks what the page `file` is now, when nothing typed here is on its way: the answer to that
    /// brings what others changed too.
    public func lookAgain(at file: String) {
        guard let page = typedPages[file], let revision = page.revision,
            page.unanswered().isEmpty, !page.hasBatch(paused: true)
        else { return }
        send(.blocks(file: file, revision: revision, grounds: pageGrounds))
    }

    /// The page `file` left the screen: what was typed goes, and the computer lets it go.
    public func closeTypedPage(_ file: String) {
        pagePauses.removeValue(forKey: file)?.cancel()
        sendBatches(of: file, paused: true)
        guard let page = typedPages[file] else { return }
        page.closing = true
        finishClosing(page)
    }

    func tookBlocks(_ page: PageBlocks, of file: String) {
        guard let local = typedPages[file] else { return }
        local.take(page)
        if page.batch != nil { sendBatches(of: file, paused: pagePauses[file] == nil) }
        finishClosing(local)
    }

    private func finishClosing(_ page: PageModel) {
        guard page.closing, page.unanswered().isEmpty, !page.hasBatch(paused: true) else { return }
        typedPages[page.file] = nil
        send(.closeBlocks(file: page.file))
    }

    func refusedBlocks(_ file: String) {
        guard let page = typedPages[file] else { return }
        if page.unanswered().isEmpty, !page.hasBatch(paused: true) {
            page.refused = true
        } else {
            notice = "The computer couldn’t save this page. Your changes are still on this phone. Copy them before quitting."
        }
    }

    /// The link is open again: what was on its way to each page is sent again, which the
    /// computer makes once, and each page is asked for as it is now.
    func resumeTypedPages() {
        for (file, page) in typedPages {
            if let (batch, steps) = page.unanswered().first {
                sendPageEdit(file, batch, steps)
            } else if page.hasBatch(paused: true) {
                sendBatches(of: file, paused: true)
            } else {
                // A computer that started again has the page anew, with new names.
                send(.blocks(file: file, grounds: pageGrounds))
            }
        }
    }
}
