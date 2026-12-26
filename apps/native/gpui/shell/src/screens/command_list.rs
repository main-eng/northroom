//! The list over a message box: a conversation's (`terminal::conversation`) and the start box's
//! (`begin`). The core says what its rows are and lays them out (`Commands`); this keeps which
//! row is lit and how far they are scrolled, and draws them with their scrollbar.

use super::microphone::placed;
use super::terminal::conversation::paint_part;
use gpui::{App, Bounds, ContentMask, Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, Window};
use kit::lists::scroll::Scroller;
use kit::motion::now;
use northroom_core::sessions::conversation::ffi::{Commands, Lead, Place};

pub struct CommandList {
    /// The row lit and the first row that shows, as the core last said.
    lit: usize,
    first: usize,
    /// Whether the person went to the row lit: with the keys, or by pressing it.
    chosen: bool,
    /// Its rows in the window as last drawn, none when it does not show.
    rows: Vec<Bounds<Pixels>>,
    /// What moved the list last (`Lead`), and the row lit before the pointer came on the
    /// list, which is lit again as it leaves: a pointer that crossed the list on its way
    /// elsewhere leaves Return picking what it did.
    lead: Lead,
    unpointed: Option<usize>,
    /// How far the list's rows are scrolled, and their scrollbar; where the list was last
    /// drawn in the window, none when it does not show; where its rows show; and the corner
    /// its marks are drawn from.
    scroll: Scroller,
    frame: Option<Bounds<Pixels>>,
    view: Bounds<Pixels>,
    corner: Point<Pixels>,
    /// Whether the trackpad gesture going on began on the list, when one began since the list
    /// showed: its moves and momentum are the list's, or not, wherever the pointer goes.
    gesture: Option<bool>,
}

/// What a move of the pointer did to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointed {
    /// The move is the list's, and nothing's under it.
    pub is_its: bool,
    /// What is drawn changed.
    pub changed: bool,
    /// The pointer is on a row, where a press picks it; none for a move that leaves what a
    /// press would do as it was.
    pub on_row: Option<bool>,
}

/// What a press on the list landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressedOn {
    Scrollbar,
    /// A row, which is lit now: the press picks it.
    Row,
    /// Anywhere else on the list, where a press does nothing.
    Ground,
}

impl Default for CommandList {
    fn default() -> Self {
        Self {
            lit: 0,
            first: 0,
            chosen: false,
            rows: Vec::new(),
            lead: Lead::Keys,
            unpointed: None,
            scroll: Scroller::default(),
            frame: None,
            view: Bounds::default(),
            corner: Point::default(),
            gesture: None,
        }
    }
}

impl CommandList {
    /// Whether the list shows, as last drawn.
    pub fn shows(&self) -> bool {
        !self.rows.is_empty()
    }

    /// Where the list was last drawn in the window; none when it does not show.
    pub fn frame(&self) -> Option<Bounds<Pixels>> {
        self.frame
    }

    /// The row lit, which Return picks.
    pub fn lit(&self) -> usize {
        self.lit
    }

    /// Whether the person went to the row lit, with the keys or by pressing it, since the list
    /// was last listed anew. A pointer that only rests on a row has chosen nothing.
    pub fn chosen(&self) -> bool {
        self.chosen
    }

    /// How the list stands, for the core to lay it out.
    pub fn place(&self) -> Place {
        Place {
            lit: self.lit,
            scrolled: self.scroll.long_offset(),
            lead: self.lead,
        }
    }

    /// Draws `list` in the view at `frame`, its marks from the frame's corner: its rows cut to
    /// where they show as they scroll, with their scrollbar, which shows a moment as the list
    /// opens with more than shows, and while the rows move. Keeps where the list and its rows
    /// are. A list `anew` starts from its first row.
    pub fn paint(
        &mut self,
        list: Commands,
        anew: bool,
        frame: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let opens = self.frame.is_none();
        (self.lit, self.first) = (list.lit, list.first);
        // The keys' row is in view now, and stays lit as the rows are scrolled.
        if self.lead == Lead::Keys {
            self.lead = Lead::Still;
        }
        if anew {
            self.start_over();
            window.request_animation_frame();
        }
        let view = placed(&list.view, frame);
        let height = f64::from(f32::from(frame.size.height));
        paint_part(&list.marks(), frame.origin, height, window, cx);
        window.with_content_mask(Some(ContentMask { bounds: view }), |window| {
            paint_part(&list.row_marks(), frame.origin, height, window, cx);
        });
        let moment = now();
        let was = self.scroll.long_offset();
        self.scroll.set_long_extent(list.view.height, list.length);
        self.scroll.scroll_to_long(list.scrolled);
        // The keys scrolled the rows: the scrollbar shows them move, as a wheel's does.
        if opens || (list.scrolled - was).abs() > 0.01 {
            self.scroll.flash(moment);
        }
        if self.scroll.tick(moment) {
            window.request_animation_frame();
        }
        self.scroll.paint_bar(window, view, moment);
        self.rows = list.rows.iter().map(|row| placed(row, frame)).collect();
        (self.frame, self.view) = (Some(placed(&list.frame, frame)), view);
        self.corner = frame.origin;
    }

    /// The list is listed again from its first row, unscrolled, the keys leading.
    pub fn start_over(&mut self) {
        (self.lit, self.first, self.lead, self.unpointed) = (0, 0, Lead::Keys, None);
        self.chosen = false;
        self.scroll.scroll_to_long(0.0);
    }

    /// The list no longer shows: the next one opens from its top, with its scrollbar new, and
    /// a gesture begun on this one is no longer the list's.
    pub fn gone(&mut self) {
        self.rows.clear();
        self.frame = None;
        self.scroll = Scroller::default();
        self.gesture = None;
        (self.lead, self.unpointed) = (Lead::Keys, None);
        self.chosen = false;
    }

    /// Up or Down while the list shows: the row lit is the one before, or after; Up from the
    /// first is the last, which the core finds. False when no list shows.
    pub fn step(&mut self, down: bool) -> bool {
        if !self.shows() {
            return false;
        }
        self.lit = if down {
            self.lit.saturating_add(1)
        } else {
            self.lit.checked_sub(1).unwrap_or(usize::MAX)
        };
        (self.lead, self.unpointed) = (Lead::Keys, None);
        self.chosen = true;
        true
    }

    /// Whether window point `at` is on the list, as last drawn.
    fn is_on(&self, at: Point<Pixels>) -> bool {
        self.frame
            .is_some_and(|frame| kit::core::contains(&frame, at))
    }

    /// The row of the list at window point `at`.
    fn row_at(&self, at: Point<Pixels>) -> Option<usize> {
        let row = self
            .rows
            .iter()
            .position(|row| kit::core::contains(row, at))?;
        Some(self.first + row)
    }

    /// The pointer leads the list from window point `at`, on it: the row under it is lit, and
    /// the row lit before it came on the list is kept to be lit again as it leaves.
    fn pointer_leads(&mut self, at: Point<Pixels>) {
        self.unpointed.get_or_insert(self.lit);
        let (x, y) = (at.x - self.corner.x, at.y - self.corner.y);
        self.lead = Lead::Pointer {
            x: f64::from(f32::from(x)),
            y: f64::from(f32::from(y)),
        };
    }

    /// The pointer moved to window point `at`. On the list, the row under it is lit and pressed
    /// with the hand; off it, the row lit before it came is lit again. While the list's
    /// scrollbar is held, its knob follows the pointer wherever it goes.
    pub fn point(&mut self, at: Point<Pixels>) -> Pointed {
        let moment = now();
        let moved = |is_its, changed| Pointed {
            is_its,
            changed,
            on_row: None,
        };
        if self.scroll.is_held() {
            return moved(true, self.scroll.pointer(at, self.view, moment));
        }
        if self.frame.is_none() {
            return moved(false, false);
        }
        let bar = self.scroll.pointer(at, self.view, moment);
        if !self.is_on(at) {
            self.pointer_let_go();
            let Some(back) = self.unpointed.take() else {
                return moved(false, bar);
            };
            let changed = back != self.lit;
            self.lit = back;
            return moved(false, bar || changed);
        }
        self.pointer_leads(at);
        let row = self.row_at(at);
        let changed = bar || row.is_some_and(|row| row != self.lit);
        self.lit = row.unwrap_or(self.lit);
        Pointed {
            is_its: true,
            changed,
            on_row: Some(row.is_some()),
        }
    }

    /// The pointer no longer leads the list: the row lit stays lit.
    fn pointer_let_go(&mut self) {
        if matches!(self.lead, Lead::Pointer { .. }) {
            self.lead = Lead::Still;
        }
    }

    /// A wheel or trackpad event on the list scrolls its rows, and never what is under it; so
    /// does the rest of a trackpad gesture begun on it, momentum and all, wherever the pointer
    /// goes, as a gesture begun elsewhere stays that view's. The row under the pointer is lit
    /// as the rows move under it. None when the event is not the list's; else whether the rows
    /// moved.
    pub fn wheel(&mut self, event: &ScrollEvent) -> Option<bool> {
        self.frame?;
        let over = self.is_on(event.position);
        match event.delta {
            ScrollDelta::Lines(_) => self.gesture = None,
            ScrollDelta::Pixels(_) if event.touch_phase == TouchPhase::Started => {
                self.gesture = Some(over);
            }
            ScrollDelta::Pixels(_) => {}
        }
        if !self.gesture.unwrap_or(over) {
            return None;
        }
        let scrolled = self.scroll.wheel(event, now());
        if scrolled && over {
            self.pointer_leads(event.position);
        }
        Some(scrolled)
    }

    /// A press at window point `at`: the scrollbar takes it, or the row it is on is lit. None
    /// for a press off the list.
    pub fn press(&mut self, at: Point<Pixels>) -> Option<PressedOn> {
        if self.frame.is_some() && self.scroll.press(at, self.view, now()) {
            // The rows move under the knob, not under the pointer: the row lit stays lit.
            self.pointer_let_go();
            return Some(PressedOn::Scrollbar);
        }
        if let Some(row) = self.row_at(at) {
            (self.lit, self.chosen) = (row, true);
            return Some(PressedOn::Row);
        }
        self.is_on(at).then_some(PressedOn::Ground)
    }

    /// The button came up. True when it held the list's scrollbar.
    pub fn release(&mut self) -> bool {
        self.scroll.release(now())
    }
}
