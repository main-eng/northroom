import SwiftUI
import XCTest

@testable import PhoneScreens

#if canImport(AppKit)
    import AppKit

    /// A row of a table is as tall as its longest cell once its words wrap: nothing runs into the
    /// row under it.
    @MainActor
    final class TableRowsTests: XCTestCase {
        static let long =
            "Bought at 7.03, stopped out at 6.73: **down $8,266**. The second try never triggered and was cancelled at 10:00"

        private func height(_ rows: [[String]]) -> CGFloat {
            NSHostingView(rootView: PageBlock.table(rows).view).fittingSize.height
        }

        func testARowIsAsTallAsItsWrappedWords() {
            let line = height([["USAR", "Bought"]])
            XCTAssertGreaterThan(height([["USAR", Self.long]]), line * 2.5)
        }
    }
#endif
