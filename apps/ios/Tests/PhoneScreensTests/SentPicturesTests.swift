import Foundation
import PhoneLink
import Testing

@testable import PhoneScreens

/// The pictures the person sent, over their words: read from what the computer says, and set in
/// rows of one height.
struct SentPicturesTests {
    private func picture(_ width: Int, _ height: Int) -> SentPicture {
        SentPicture(file: "/log/ab12.png", name: "Screenshot.png", width: width, height: height)
    }

    @Test func whatThePersonAskedIsReadWithItsPictures() {
        let told = Data(
            (#"{"type":"history","session":"s1","conversation":"c1","from":0,"total":1,"parts":["#
                + #"{"part":"you","text":"Look\n\nScreenshot.png","words":"Look","pictures":["#
                + #"{"file":"/log/ab12.png","name":"Screenshot.png","width":1179,"height":2556}]}]}"#).utf8)
        #expect(
            Tell(told)
                == .history(
                    session: "s1", conversation: "c1", from: 0, total: 1,
                    [
                        Part(
                            part: "you", text: "Look\n\nScreenshot.png", words: "Look",
                            pictures: [picture(1179, 2556)])
                    ]))
    }

    @Test func aPictureIsWholeAndNeverEnlarged() {
        #expect(SentSizes.fitted(picture(2560, 1600), in: SentSizes.alone) == CGSize(width: 240, height: 150))
        #expect(SentSizes.fitted(picture(1200, 2400), in: SentSizes.alone) == CGSize(width: 100, height: 200))
        #expect(SentSizes.fitted(picture(40, 20), in: SentSizes.alone) == CGSize(width: 40, height: 20))
        // A whole page's screenshot is no sliver, and one no wider than that is its own width.
        #expect(SentSizes.fitted(picture(1000, 20_000), in: SentSizes.alone) == CGSize(width: 48, height: 200))
        #expect(SentSizes.fitted(picture(30, 6000), in: SentSizes.alone) == CGSize(width: 30, height: 200))
        // What a computer says is no size is drawn as something, not as nothing.
        #expect(SentSizes.fitted(picture(0, 0), in: SentSizes.alone) == CGSize(width: 1, height: 1))
    }

    @Test func severalStandInRowsOfOneHeightThatFitThePhone() {
        let rows = SentSizes.rows(of: [picture(1200, 2400), picture(2560, 1600), picture(1300, 325)])
        #expect(rows.map { $0.map(\.size.width) } == [[60, 192], [240]])
        #expect(rows[0].allSatisfy { $0.size.height == 120 })
        #expect(rows[1][0].size.height == 60)
        #expect(SentSizes.rows(of: []).isEmpty)
        #expect(SentSizes.rows(of: [picture(1200, 2400)])[0][0].size.height == 200)
    }
}
