import Foundation
import PhoneLink
import Testing
import WebKit

@testable import PhoneScreens

/// A request of a live page's web view, as WebKit hands one over, keeping what it was told.
@MainActor
private final class Asked: NSObject, @MainActor WKURLSchemeTask {
    let request = URLRequest(url: URL(string: "nr://files/Apps.html")!)
    private(set) var status: Int?
    private(set) var body = Data()
    private(set) var finished = false
    private(set) var failure: URLError.Code?

    func didReceive(_ response: URLResponse) { status = (response as? HTTPURLResponse)?.statusCode }
    func didReceive(_ data: Data) { body += data }
    func didFinish() { finished = true }
    func didFailWithError(_ error: any Error) { failure = (error as? URLError)?.code }

    /// Whether it was answered, either way: WebKit takes each task's end once.
    var ended: Bool { finished || failure != nil }
}

/// How the requests of a live page's web view are answered on a phone.
@MainActor
struct LiveRequestsTests {
    @Test func anAnswerLongerThanAPieceIsAskedForUntilItIsWhole() {
        var requests = LiveRequests()
        let task = Asked()
        let number = requests.start(task)
        let first = Fetched(request: number, status: 200, from: 0, size: 6, data: Data("Mil".utf8))
        #expect(requests.take(first) == .more(from: 3))
        #expect(
            requests.take(Fetched(request: number, status: nil, from: 3, size: 6, data: Data("k!!".utf8))) == .nothing)
        #expect(task.finished && task.status == 200 && task.body == Data("Milk!!".utf8))
        #expect(requests.count == 0)
    }

    /// A page asks for everything at once. When the link ends, none of what it asked is answered
    /// on the next: each request fails then, so the page is not left loading.
    @Test func everyRequestOnItsWayFailsWhenTheLinkEnds() {
        var requests = LiveRequests()
        let waiting = (0..<3).map { _ in Asked() }
        let numbers = waiting.map { requests.start($0) }
        // One is half come.
        _ = requests.take(Fetched(request: numbers[1], status: 200, from: 0, size: 10, data: Data("12345".utf8)))
        requests.failAll(.networkConnectionLost)
        #expect(waiting.allSatisfy { $0.failure == .networkConnectionLost && !$0.finished })
        #expect(requests.count == 0)
        // What comes for them after is let go.
        #expect(
            requests.take(Fetched(request: numbers[1], status: nil, from: 5, size: 10, data: Data("67890".utf8)))
                == .nothing)
        #expect(waiting[1].body == Data("12345".utf8))
    }

    /// A request that can't be sent fails at once: one too long for the link, which would end
    /// it, or one asked while there is no link.
    @Test func aRequestThatCanNotBeSentFailsAtOnce() {
        var requests = LiveRequests()
        let long = Asked()
        let alone = Asked()
        let other = Asked()
        requests.unsent(requests.start(long), why: .tooLong)
        requests.unsent(requests.start(alone), why: .noLink)
        _ = requests.start(other)
        #expect(long.failure == .dataLengthExceedsMaximum)
        #expect(alone.failure == .networkConnectionLost)
        #expect(!other.ended)
        #expect(requests.count == 1)
    }

    @Test func aPageTheComputerNoLongerRunsFailsAndAStoppedRequestTakesNothing() {
        var requests = LiveRequests()
        let gone = Asked()
        let stopped = Asked()
        let goneNumber = requests.start(gone)
        let stoppedNumber = requests.start(stopped)
        #expect(
            requests.take(Fetched(request: goneNumber, status: LiveRequests.gone, from: 0, size: 0, data: Data()))
                == .nothing)
        #expect(gone.failure == .resourceUnavailable)
        requests.stop(stopped)
        #expect(
            requests.take(Fetched(request: stoppedNumber, status: 200, from: 0, size: 2, data: Data("hi".utf8)))
                == .nothing)
        requests.failAll(.networkConnectionLost)
        #expect(!stopped.ended)
    }
}
