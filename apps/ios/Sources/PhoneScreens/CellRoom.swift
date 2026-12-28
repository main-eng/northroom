import SwiftUI

/// One cell of a table that is as wide as its words: no wider than `widest`, and as tall as they
/// are once wrapped there. A frame with a largest width does not do this inside a grid at its own
/// size: it asks how tall the words are on one line, then wraps them over the row below.
struct CellRoom: Layout {
    let widest: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let words = subviews.first else { return .zero }
        let room = min(proposal.width ?? widest, widest)
        return words.sizeThatFits(ProposedViewSize(width: room, height: nil))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(width: min(bounds.width, widest), height: nil))
    }
}
