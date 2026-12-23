//! A selection dragged past the edge of the view it is made in: the view scrolls that way, the
//! faster the further past, and the selection runs to what the edge shows, for as long as the
//! pointer is held there. Every file view selects through this, at the pace a conversation
//! scrolls (`conversation_edge_scroll`).

use gpui::{Bounds, Context, Pixels, Point, Window, point, px};
use kit::core::contains;
use kit::lists::scroll::Scroller;
use kit::motion::now;
use northroom_core::sessions::conversation::ffi::conversation_edge_scroll;

/// Where a drag that selects is, while the button is held.
#[derive(Default)]
pub struct DragEdge {
    pointer: Option<Point<Pixels>>,
    /// When the view last scrolled for it, while the pointer is past an edge.
    at: Option<f64>,
    /// A frame is asked for that scrolls on.
    waiting: bool,
}

impl DragEdge {
    /// The button came up, which ends the drag.
    pub fn release(&mut self) {
        self.pointer = None;
        self.at = None;
    }
}

/// What scrolls while a selection is dragged in a view: where in the window it shows, and how
/// it scrolls down and, where it does, across.
pub struct Room<'a> {
    pub shown: Bounds<Pixels>,
    pub down: &'a mut Scroller,
    pub across: Option<&'a mut Scroller>,
    pub edge: &'a mut DragEdge,
}

/// A view whose words or cells are selected by dragging.
pub trait DragSelects: Sized + 'static {
    /// `None` while the view shows nothing to select in.
    fn room(&mut self) -> Option<Room<'_>>;

    /// Takes the selection to window point `at`, which is in the room.
    fn select_to(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>);
}

/// Whether the pointer at `at` is far enough from a press at `from` to be a drag.
pub fn is_drag(from: Point<Pixels>, at: Point<Pixels>) -> bool {
    let far = px(4.0);
    (from.x - at.x).abs() >= far || (from.y - at.y).abs() >= far
}

/// The point in `shown` nearest `at`.
fn nearest(at: Point<Pixels>, shown: Bounds<Pixels>) -> Point<Pixels> {
    let end = shown.bottom_right() - point(px(1.0), px(1.0));
    point(
        at.x.min(end.x).max(shown.origin.x),
        at.y.min(end.y).max(shown.origin.y),
    )
}

/// The pointer is at window point `at` with the button held from a press that selects.
pub fn drag<V: DragSelects>(
    view: &mut V,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let Some(room) = view.room() else { return };
    let shown = room.shown;
    room.edge.pointer = Some(at);
    view.select_to(nearest(at, shown), window, cx);
    if !contains(&shown, at) {
        scroll_on(view, window, cx);
    }
}

/// Asks for the next frame to scroll on, once.
fn scroll_on<V: DragSelects>(view: &mut V, window: &Window, cx: &Context<V>) {
    let Some(room) = view.room() else { return };
    if std::mem::replace(&mut room.edge.waiting, true) {
        return;
    }
    let view = cx.weak_entity();
    window.on_next_frame(move |window, cx| {
        let _ = view.update(cx, |view, cx| step(view, window, cx));
    });
}

/// Scrolls as far as the time since the last frame asks, and takes the selection along.
fn step<V: DragSelects>(view: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let Some(room) = view.room() else { return };
    room.edge.waiting = false;
    let Some(at) = room.edge.pointer else { return };
    let shown = room.shown;
    if contains(&shown, at) {
        room.edge.at = None;
        return;
    }
    let moment = now();
    // The first frame past the edge starts the clock.
    let began = room.edge.at.replace(moment);
    let seconds = moment - began.unwrap_or(moment);
    let past = |at: Pixels, start: Pixels, length: Pixels| {
        conversation_edge_scroll(f64::from(at - start), f64::from(length), seconds)
    };
    let mut moved = scrolled(room.down, past(at.y, shown.origin.y, shown.size.height));
    if let Some(across) = room.across {
        moved |= scrolled(across, past(at.x, shown.origin.x, shown.size.width));
    }
    if moved {
        view.select_to(nearest(at, shown), window, cx);
        cx.notify();
    }
    // At the end of what there is, the next move of the pointer starts it again.
    if moved || began.is_none() {
        scroll_on(view, window, cx);
    } else if let Some(room) = view.room() {
        room.edge.at = None;
    }
}

/// Scrolls `scroller` by `by` points; whether it moved.
fn scrolled(scroller: &mut Scroller, by: f64) -> bool {
    let was = scroller.long_offset();
    if by != 0.0 {
        scroller.scroll_to_long(was + by);
    }
    scroller.long_offset() != was
}
