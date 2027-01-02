//! The emulator and the process behind a terminal: `alacritty_terminal` runs the shell on a
//! pseudo-terminal, parses its output on its own thread and keeps the grid and scrollback.
//!
//! This is the only module that knows that library. It takes and gives Northroom's own types
//! (`cells`), so another emulator replaces this module alone: the session (`terminal`), the
//! frame (`frame`) and the boundary never see the library's types.

use super::cells::{
    Cell, Colour, Cursor, CursorShape, Found, GridSize, Modes, MouseTracking, Rgb as Rgb8, Scroll,
    SelectionKind, Side as CellSide, Span, Style, Underline, Word,
};
use super::input::{CellAt, Modifiers, MouseAction};
use super::launch::Launch;
use super::{Extent, Keep, Queried, Shared, TextArea};
use crate::Relock;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Indexed, Scroll as GridScroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell as GridCell, Flags};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::{viewport_to_point, Config, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{
    Color, CursorShape as GridCursorShape, CursorStyle, NamedColor, Processor, Rgb,
};
use northroom_media::{MediaError, MediaResult};
use std::borrow::Cow;
use std::sync::{Arc, Mutex, TryLockError};

pub(super) mod kept;
mod replay;
use std::time::{Duration, Instant};

const SCROLLBACK_LINES: usize = 10_000;

/// The characters a find's pattern escapes, so what is typed is found as it is typed: every
/// character the pattern language gives a meaning.
const PATTERN_MEANINGS: &str = "\\.+*?()|[]{}^$#&-~";

/// The grid size as the emulator measures it.
#[derive(Clone, Copy)]
struct Dims(GridSize);

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.0.lines
    }

    fn screen_lines(&self) -> usize {
        self.0.lines
    }

    fn columns(&self) -> usize {
        self.0.columns
    }
}

fn window_size(area: TextArea) -> WindowSize {
    WindowSize {
        num_lines: area.grid.lines as u16,
        num_cols: area.grid.columns as u16,
        cell_width: area.cell.0 as u16,
        cell_height: area.cell.1 as u16,
    }
}

fn terminal_error(action: &str, cause: impl std::fmt::Display) -> MediaError {
    MediaError(format!("{action}: {cause}"))
}

/// A session's emulator and the process feeding it.
pub(super) struct Engine {
    term: Arc<FairMutex<Term<Listener>>>,
    /// Set while a process runs; input and replies go through it.
    sender: Mutex<Option<EventLoopSender>>,
    /// Parses output that arrives in pieces from another computer (`Engine::feed_on`), so a
    /// sequence cut between two pieces is still read whole.
    parser: Mutex<Processor>,
    /// What is said to the keeper that holds the session's shell, while one does.
    side: Mutex<Option<Arc<kept::Side>>>,
    /// What a find (⌘F) looks for, and the match shown, while one is open. Locked only with
    /// the emulator already held.
    finding: Mutex<Option<Finding>>,
}

/// A find in a session's text.
struct Finding {
    pattern: RegexSearch,
    shown: Option<Match>,
}

/// Takes each piece of a session's output as it is read.
pub(super) type Sink = Box<dyn Fn(&[u8]) + Send>;

/// Who follows a session's output from elsewhere, each with the number it follows under.
#[derive(Default)]
pub(super) struct Followers(Vec<(u64, Sink)>);

impl Followers {
    pub(super) fn tell(&self, bytes: &[u8]) {
        for (_, sink) in &self.0 {
            sink(bytes);
        }
    }

    pub(super) fn leave(&mut self, follower: u64) {
        self.0.retain(|(number, _)| *number != follower);
    }
}

impl Engine {
    /// An emulator `grid` large that reports to `shared`, with no process yet.
    pub(super) fn new(shared: &Arc<Shared>, grid: GridSize) -> Self {
        let term = Term::new(
            Config {
                scrolling_history: SCROLLBACK_LINES,
                // A blinking block until the program asks for another style.
                default_cursor_style: CursorStyle {
                    shape: GridCursorShape::Block,
                    blinking: true,
                },
                ..Config::default()
            },
            &Dims(grid),
            Listener(Arc::clone(shared)),
        );
        Self {
            term: Arc::new(FairMutex::new(term)),
            sender: Mutex::new(None),
            parser: Mutex::new(Processor::new()),
            side: Mutex::new(None),
            finding: Mutex::new(None),
        }
    }

    /// Hands `sink` the bytes that bring a fresh emulator of this size to this one's state, to
    /// this `extent` (`replay`), then the session's output as it is read. Nothing is lost or
    /// told twice between the two: holding the followers stops the reader taking more output
    /// (`TappedPty::read`), and the emulator's fair lock is given only once the reader has
    /// parsed all it took. Output a program holds back for one update of its screen is the
    /// exception: it is in neither, and the program's next update shows it.
    pub(super) fn follow(
        &self,
        followers: &Mutex<Followers>,
        follower: u64,
        extent: Extent,
        sink: Sink,
    ) {
        let mut followers = followers.relock();
        let term = self.term.lock();
        sink(&replay::of(&term, extent));
        followers.leave(follower);
        followers.0.push((follower, sink));
    }

    /// The emulator's state as a follower is given it.
    #[cfg(test)]
    pub(super) fn state(&self, extent: Extent) -> Vec<u8> {
        replay::of(&self.term.lock(), extent)
    }

    /// Shows `bytes` from a session on another computer, which arrive in pieces.
    pub(super) fn feed_on(&self, bytes: &[u8]) {
        self.parser.relock().advance(&mut *self.term.lock(), bytes);
    }

    /// Starts `launch` on a pseudo-terminal `area` large, read by this emulator. With `keep`
    /// a keeper holds the shell, so it outlives this app (ADR-0017); a keeper that can't be
    /// started is said so, and the shell runs under this app as it would with none.
    pub(super) fn spawn(
        &self,
        shared: &Arc<Shared>,
        launch: &Launch,
        keep: Option<&Keep>,
        area: TextArea,
    ) -> MediaResult<()> {
        if let Some(keep) = keep {
            match kept::start(keep, launch, area) {
                Ok(link) => return self.join(shared, link).map(|_| ()),
                Err(error) => eprintln!("terminal\tno keeper holds the session: {error}"),
            }
        }
        let pty = tty::new(&process_options(launch), window_size(area), 0)
            .map_err(|cause| terminal_error("start the shell process", cause))?;
        self.read_from(
            shared,
            TappedPty::new(Process::Own(pty), Arc::clone(shared)),
        )
    }

    /// Shows the session the keeper behind `link` holds: first what the keeper kept of its
    /// output, then what its shell writes from here on. What a program asked the terminal in
    /// the kept output was answered when it asked, and is not answered again: the emulator
    /// has nothing to write to until the reader starts.
    ///
    /// The kept output was laid out for the terminal's size as the shell's program knows it,
    /// so the emulator takes that size to show it. Returns it, for the session to fit to its
    /// view from.
    pub(super) fn join(
        &self,
        shared: &Arc<Shared>,
        link: northroom_keeper::link::Link,
    ) -> MediaResult<Option<GridSize>> {
        let joined = |cause| terminal_error("join the session's keeper", cause);
        let mut kept = kept::Kept::of(link).map_err(joined)?;
        let earlier = kept.take_kept().map_err(joined)?;
        let grid = kept.grid();
        if let Some(grid) = grid {
            self.term.lock().resize(Dims(grid));
        }
        *self.side.relock() = Some(kept.side());
        let mut pty = TappedPty::new(Process::Kept(kept), Arc::clone(shared));
        // The agent is found before its earlier reports are heard, as it would have been.
        pty.follow_agent(true);
        self.feed(&earlier);
        // What an agent asked of the app and had an answer to was done, and is not done again
        // (`activity::TOOL_ANSWERED_PREFIX`). What it asked while the app was away still waits.
        let waits = pty.hear(&earlier);
        // Nor is a conversation it opened then one it has just opened.
        shared.state.relock().session.take_opened();
        self.read_from(shared, pty)?;
        if !waits.is_empty() {
            let shared = Arc::clone(shared);
            crate::sessions::tools::asked(super::Terminal { shared }, waits);
        }
        Ok(grid)
    }

    /// Has the emulator read `pty` on a thread of its own.
    fn read_from(&self, shared: &Arc<Shared>, pty: TappedPty) -> MediaResult<()> {
        watch_foreground(&pty, shared);
        let event_loop = EventLoop::new(
            Arc::clone(&self.term),
            Listener(Arc::clone(shared)),
            pty,
            false,
            false,
        )
        .map_err(|cause| terminal_error("start the terminal reader", cause))?;
        *self.sender.relock() = Some(event_loop.channel());
        let _reader = event_loop.spawn();
        Ok(())
    }

    /// The process has ended; nothing more is sent to it.
    pub(super) fn ended(&self) {
        *self.sender.relock() = None;
        self.side.relock().take();
    }

    /// Ends the process and its reader. A shell a keeper holds is told to end; one this app
    /// runs ends as its terminal closes.
    pub(super) fn shut_down(&self) {
        if let Some(side) = self.side.relock().take() {
            side.end();
        }
        self.stop_reading();
    }

    /// Stops reading the process. A shell a keeper holds runs on.
    fn stop_reading(&self) {
        if let Some(sender) = self.sender.relock().take() {
            let _ = sender.send(Msg::Shutdown);
        }
    }

    /// Stops without telling the keeper anything, as an app that crashed does.
    #[cfg(test)]
    pub(super) fn vanish(&self) {
        self.side.relock().take();
        self.stop_reading();
    }

    /// Whether a keeper holds the session's shell, so it outlives this app.
    pub(super) fn is_kept(&self) -> bool {
        self.side.relock().is_some()
    }

    /// Leaves the session to its keeper as the app quits: the keeper is given the screen as
    /// it is now, for the app that joins next, and the shell runs on. A session with no keeper
    /// ends, as `shut_down`.
    pub(super) fn leave(&self, shared: &Shared) {
        if self.is_kept() {
            self.keep_head(shared);
            self.side.relock().take();
            return self.stop_reading();
        }
        self.shut_down();
    }

    /// Gives the keeper a new head once the shell has written enough since the last one.
    pub(super) fn keep_head_if_due(&self, shared: &Shared) {
        let due = self
            .side
            .relock()
            .as_ref()
            .is_some_and(|side| side.head_is_due());
        if due {
            self.keep_head(shared);
        }
    }

    /// Gives the keeper the session as it shows now: the emulator's state as the bytes that
    /// bring a fresh one to it (`replay`), then the program's last reports about itself
    /// (`Signals::again`). The reader is held still as for a follower (`follow`), so this is
    /// what every byte read so far came to, and the keeper lets go of those bytes.
    fn keep_head(&self, shared: &Shared) {
        let Some(side) = self.side.relock().clone() else {
            return;
        };
        let (at, mut bytes) = {
            let _still = shared.followers.relock();
            let term = self.term.lock();
            (side.mark(), replay::of(&term, Extent::Whole))
        };
        bytes.extend_from_slice(shared.signals.relock().again().as_bytes());
        side.head(at, &bytes);
    }

    /// Sends bytes to the process, if one is running.
    pub(super) fn send(&self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if let Some(sender) = self.sender.relock().as_ref() {
            let _ = sender.send(Msg::Input(Cow::Owned(bytes)));
        }
    }

    /// Resizes the grid to `area` and tells the process.
    pub(super) fn resize(&self, area: TextArea) {
        self.term.lock().resize(Dims(area.grid));
        if let Some(sender) = self.sender.relock().as_ref() {
            let _ = sender.send(Msg::Resize(window_size(area)));
        }
    }

    /// Shows `bytes` as if the process had written them: the notice that the shell ended.
    pub(super) fn feed(&self, bytes: &[u8]) {
        let mut parser: Processor = Processor::new();
        parser.advance(&mut *self.term.lock(), bytes);
    }

    pub(super) fn modes(&self) -> Modes {
        modes_of(*self.term.lock().mode())
    }

    pub(super) fn scroll(&self, scroll: Scroll) {
        self.term.lock().scroll_display(match scroll {
            Scroll::Lines(lines) => GridScroll::Delta(lines),
            Scroll::PageUp => GridScroll::PageUp,
            Scroll::PageDown => GridScroll::PageDown,
            Scroll::Top => GridScroll::Top,
            Scroll::Bottom => GridScroll::Bottom,
        });
    }

    /// Typing clears the selection and shows the newest output.
    pub(super) fn typed(&self) {
        let mut term = self.term.lock();
        term.selection = None;
        term.scroll_display(GridScroll::Bottom);
    }

    /// Left-button selection at `at` on visible `line`: cells, words on a double click, lines on
    /// a triple click; Shift extends the selection. Dragging past the top or bottom scrolls one
    /// line per event: older output above the top, newer below the bottom.
    pub(super) fn select(
        &self,
        action: MouseAction,
        at: &CellAt,
        line: usize,
        clicks: u32,
        modifiers: Modifiers,
    ) {
        let mut term = self.term.lock();
        if action == MouseAction::Drag && at.line != line as i32 {
            term.scroll_display(GridScroll::Delta(-at.line.signum()));
        }
        let point = viewport_to_point(
            term.grid().display_offset(),
            Point::new(line, Column(at.column)),
        );
        let side = side_of(at.side);
        match action {
            MouseAction::Press => press_selection(&mut term, point, side, clicks, modifiers),
            MouseAction::Drag => {
                if let Some(selection) = term.selection.as_mut() {
                    selection.update(point, side);
                }
            }
            MouseAction::Release | MouseAction::WheelUp | MouseAction::WheelDown => {
                // A click that selected nothing leaves nothing selected.
                if term.selection.as_ref().is_some_and(Selection::is_empty) {
                    term.selection = None;
                }
            }
        }
    }

    /// A right click on `column` of visible `line`: what is selected stays when it is there, else
    /// the word there is selected. On a blank nothing changes.
    pub(super) fn select_for_menu(&self, line: usize, column: usize) {
        let mut term = self.term.lock();
        let Some(point) = point_in_view(&term, line, column) else {
            return;
        };
        let cell = &term.grid()[point];
        let (wide, blank) = (
            cell.flags.contains(Flags::WIDE_CHAR),
            cell.c.is_whitespace(),
        );
        let selection = term.selection.as_ref();
        let selected = selection.and_then(|selection| selection.to_range(&term));
        if !blank && !is_selected(selected.as_ref(), point, wide) {
            term.selection = Some(Selection::new(SelectionType::Semantic, point, Side::Left));
        }
    }

    /// The word that shows at `column` of visible `line`, as `terminal::paths` reads one
    /// (everything between two blanks), over every row it wraps across. `None` on a blank.
    pub(super) fn word_at(&self, line: usize, column: usize) -> Option<Word> {
        let term = self.term.lock();
        let point = point_in_view(&term, line, column)?;
        let in_word = |cell: &GridCell| !cell.c.is_whitespace();
        if !in_word(&term.grid()[point]) {
            return None;
        }
        let start = edge_of(&term, point, before, &in_word);
        let end = edge_of(&term, point, after, &in_word);
        Some(word_between(&term, start, end))
    }

    /// The link its program wrote around the text at `column` of visible `line` (OSC 8): its
    /// address, and the cells it covers there.
    pub(super) fn hyperlink_at(&self, line: usize, column: usize) -> Option<(String, Span)> {
        let term = self.term.lock();
        let point = point_in_view(&term, line, column)?;
        let link = term.grid()[point].hyperlink()?;
        let on_link = |cell: &GridCell| cell.hyperlink().as_ref() == Some(&link);
        let offset = term.grid().display_offset();
        let span = Span {
            from: visible(edge_of(&term, point, before, &on_link), offset),
            to: visible(edge_of(&term, point, after, &on_link), offset),
        };
        Some((link.uri().to_owned(), span))
    }

    /// Finds `query` in the session's text, the scrollback included, whatever the case of its
    /// letters, and shows the match nearest the end, brought into view. False when it is
    /// nowhere; an empty `query` finds nothing and stops finding.
    pub(super) fn find(&self, query: &str) -> bool {
        let mut term = self.term.lock();
        let mut finding = self.finding.relock();
        *finding = None;
        if query.is_empty() {
            return false;
        }
        let pattern = match RegexSearch::new(&pattern_of(query)) {
            Ok(pattern) => pattern,
            Err(error) => {
                eprintln!(
                    "terminal\tcan't look for {} characters: {error}",
                    query.len()
                );
                return false;
            }
        };
        let finding = finding.insert(Finding {
            pattern,
            shown: None,
        });
        let end = Point::new(term.grid().bottommost_line(), term.grid().last_column());
        show_found(&mut term, finding, end, Direction::Left)
    }

    /// Shows the match before the one shown (`older`, up the scrollback) or after it, going
    /// round at the ends. False when there is none, or no find is open.
    pub(super) fn find_next(&self, older: bool) -> bool {
        let mut term = self.term.lock();
        let mut finding = self.finding.relock();
        let Some(finding) = finding.as_mut() else {
            return false;
        };
        let end = Point::new(term.grid().bottommost_line(), term.grid().last_column());
        let (origin, direction) = match (finding.shown.as_ref(), older) {
            (None, _) => (end, Direction::Left),
            (Some(shown), true) => (
                shown.start().sub(&*term, Boundary::None, 1),
                Direction::Left,
            ),
            (Some(shown), false) => (
                shown.start().add(&*term, Boundary::None, 1),
                Direction::Right,
            ),
        };
        let origin = origin.grid_clamp(&*term, Boundary::Grid);
        show_found(&mut term, finding, origin, direction)
    }

    /// Stops finding: nothing is marked any more.
    pub(super) fn find_end(&self) {
        let _term = self.term.lock();
        *self.finding.relock() = None;
    }

    /// The places in view the find matches, the one shown marked so; none while no find is
    /// open.
    pub(super) fn found_in_view(&self) -> Vec<Found> {
        let term = self.term.lock();
        let mut finding = self.finding.relock();
        let Some(finding) = finding.as_mut() else {
            return Vec::new();
        };
        let offset = term.grid().display_offset();
        let top = Line(-(offset as i32));
        let bottom = top + (term.screen_lines() as i32 - 1);
        let shown = finding.shown.clone();
        RegexIter::new(
            Point::new(top, Column(0)),
            Point::new(bottom, term.grid().last_column()),
            Direction::Right,
            &term,
            &mut finding.pattern,
        )
        .map(|found| Found {
            span: Span {
                from: visible(*found.start(), offset),
                to: visible(*found.end(), offset),
            },
            shown: shown.as_ref() == Some(&found),
        })
        .collect()
    }

    /// The selected text, or an empty string.
    pub(super) fn selected_text(&self) -> String {
        self.term.lock().selection_to_string().unwrap_or_default()
    }

    /// Selects everything, the scrollback included.
    pub(super) fn select_all(&self) {
        let mut term = self.term.lock();
        let (top, bottom) = (term.grid().topmost_line(), term.grid().bottommost_line());
        let last = term.grid().last_column();
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(top, Column(0)),
            Side::Left,
        );
        selection.update(Point::new(bottom, last), Side::Right);
        term.selection = Some(selection);
    }

    /// The whole session's text, scrollback included, read without selecting.
    pub(super) fn everything_shown(&self) -> String {
        let term = self.term.lock();
        let (top, bottom) = (term.grid().topmost_line(), term.grid().bottommost_line());
        let last = term.grid().last_column();
        term.bounds_to_string(Point::new(top, Column(0)), Point::new(bottom, last))
    }

    /// Hands `build` the visible cells, top to bottom and left to right, and the cursor, with
    /// the emulator held still. `build` must not lock the session's state.
    pub(super) fn read<T>(
        &self,
        build: impl FnOnce(&mut dyn Iterator<Item = Cell<'_>>, Cursor) -> T,
    ) -> T {
        let term = self.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let point = content.cursor.point;
        let cursor = Cursor {
            line: point.line.0 + offset,
            column: point.column.0,
            shape: shape_of(content.cursor.shape),
            blinking: term.cursor_style().blinking,
            wide: term.grid()[point].flags.contains(Flags::WIDE_CHAR),
        };
        let selection = content.selection;
        let mut cells = content
            .display_iter
            .filter(|indexed| !is_spacer(indexed.flags))
            .map(|indexed| cell_of(&indexed, offset, selection.as_ref()));
        build(&mut cells, cursor)
    }
}

/// The second half of a wide character, or the blank a wide character left at a line's end.
fn is_spacer(flags: Flags) -> bool {
    flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
}

/// The grid point of the cell at `column` of visible `line`, its wide character's when it is
/// the second half of one. `None` past the grid.
fn point_in_view(term: &Term<Listener>, line: usize, column: usize) -> Option<Point> {
    if line >= term.screen_lines() || column >= term.columns() {
        return None;
    }
    let point = viewport_to_point(
        term.grid().display_offset(),
        Point::new(line, Column(column)),
    );
    let second_half = term.grid()[point].flags.contains(Flags::WIDE_CHAR_SPACER);
    Some(match second_half {
        true => Point::new(point.line, point.column - 1),
        false => point,
    })
}

/// `point` as a visible line and a column, the view scrolled back `offset` lines.
fn visible(point: Point, offset: usize) -> (i32, usize) {
    (point.line.0 + offset as i32, point.column.0)
}

/// The cell before `point` in the line its program wrote: to its left, or the last of the row
/// above when that row runs on into this one.
fn before(term: &Term<Listener>, point: Point) -> Option<Point> {
    if point.column.0 > 0 {
        return Some(Point::new(point.line, point.column - 1));
    }
    let (above, last) = (point.line - 1i32, term.grid().last_column());
    let runs_on = above >= term.grid().topmost_line()
        && term.grid()[above][last].flags.contains(Flags::WRAPLINE);
    runs_on.then(|| Point::new(above, last))
}

/// The cell after `point` in the line its program wrote: to its right, or the first of the row
/// below when this row runs on into it.
fn after(term: &Term<Listener>, point: Point) -> Option<Point> {
    let last = term.grid().last_column();
    if point.column < last {
        return Some(Point::new(point.line, point.column + 1));
    }
    let runs_on = point.line < term.grid().bottommost_line()
        && term.grid()[point.line][last]
            .flags
            .contains(Flags::WRAPLINE);
    runs_on.then(|| Point::new(point.line + 1, Column(0)))
}

/// The last cell from `point` one way (`step`) that is still `within` what `point` is in.
fn edge_of(
    term: &Term<Listener>,
    point: Point,
    step: fn(&Term<Listener>, Point) -> Option<Point>,
    within: &dyn Fn(&GridCell) -> bool,
) -> Point {
    let (mut edge, mut at) = (point, point);
    while let Some(next) = step(term, at) {
        at = next;
        let cell = &term.grid()[next];
        if is_spacer(cell.flags) {
            continue;
        }
        if !within(cell) {
            break;
        }
        edge = next;
    }
    edge
}

/// The text from `start` to `end`, both included, and the visible cell of each character.
fn word_between(term: &Term<Listener>, start: Point, end: Point) -> Word {
    let offset = term.grid().display_offset();
    let mut word = Word {
        text: String::new(),
        cells: Vec::new(),
    };
    let mut at = Some(start);
    while let Some(point) = at {
        let cell = &term.grid()[point];
        if !is_spacer(cell.flags) {
            let marks = cell.zerowidth().unwrap_or(&[]);
            for character in std::iter::once(&cell.c).chain(marks) {
                word.cells.push((word.text.len(), visible(point, offset)));
                word.text.push(*character);
            }
        }
        at = (point != end).then(|| after(term, point)).flatten();
    }
    word
}

/// The pattern that finds `query` as it is typed, whatever the case of its letters.
fn pattern_of(query: &str) -> String {
    let mut pattern = String::from("(?i)");
    for character in query.chars() {
        if PATTERN_MEANINGS.contains(character) {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

/// Shows the match of `finding` nearest `origin` going `direction`, round past the ends,
/// brought into view. False when there is none.
fn show_found(
    term: &mut Term<Listener>,
    finding: &mut Finding,
    origin: Point,
    direction: Direction,
) -> bool {
    let found = term.search_next(&mut finding.pattern, origin, direction, Side::Left, None);
    if let Some(found) = &found {
        term.scroll_to_point(*found.start());
    }
    finding.shown = found;
    finding.shown.is_some()
}

fn cell_of<'a>(
    indexed: &Indexed<&'a GridCell>,
    offset: i32,
    selection: Option<&SelectionRange>,
) -> Cell<'a> {
    let flags = indexed.flags;
    let wide = flags.contains(Flags::WIDE_CHAR);
    Cell {
        line: (indexed.point.line.0 + offset).max(0) as usize,
        column: indexed.point.column.0,
        character: shown_character(indexed.c),
        marks: indexed.cell.zerowidth().unwrap_or(&[]),
        wide,
        foreground: colour_of(indexed.fg),
        background: colour_of(indexed.bg),
        underline_colour: indexed.cell.underline_color().map(colour_of),
        style: style_of(flags),
        selected: is_selected(selection, indexed.point, wide),
    }
}

/// What a cell's character shows as. The emulator keeps a tab in the cell it started at, for
/// copying, and that cell is as blank as the rest of the cells the tab spans: drawn as a
/// character, it took a cell of the run and drew what followed it a cell to the left.
fn shown_character(character: char) -> char {
    match character {
        '\t' => ' ',
        other => other,
    }
}

/// Whether a cell is inside the selection. A wide character is one cell here and two in the
/// grid; selecting either half selects it.
fn is_selected(selection: Option<&SelectionRange>, point: Point, wide: bool) -> bool {
    selection.is_some_and(|range| {
        range.contains(point) || (wide && range.contains(Point::new(point.line, point.column + 1)))
    })
}

fn style_of(flags: Flags) -> Style {
    let underline = if flags.contains(Flags::DOUBLE_UNDERLINE) {
        Underline::Double
    } else if flags.intersects(Flags::ALL_UNDERLINES) {
        Underline::Single
    } else {
        Underline::None
    };
    Style {
        bold: flags.contains(Flags::BOLD),
        italic: flags.contains(Flags::ITALIC),
        dim: flags.contains(Flags::DIM),
        inverse: flags.contains(Flags::INVERSE),
        hidden: flags.contains(Flags::HIDDEN),
        strikeout: flags.contains(Flags::STRIKEOUT),
        underline,
    }
}

fn colour_of(color: Color) -> Colour {
    match color {
        Color::Spec(rgb) => Colour::Rgb(Rgb8 {
            r: rgb.r,
            g: rgb.g,
            b: rgb.b,
        }),
        Color::Indexed(index) => Colour::Indexed(index),
        Color::Named(name) => named_colour(name),
    }
}

fn named_colour(name: NamedColor) -> Colour {
    let index = name as usize;
    let dim = NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize;
    match name {
        NamedColor::Background => Colour::Background,
        NamedColor::Foreground
        | NamedColor::BrightForeground
        | NamedColor::DimForeground
        | NamedColor::Cursor => Colour::Foreground,
        // The dim colours reuse the normal ones.
        _ if dim.contains(&index) => Colour::Indexed((index - dim.start()) as u8),
        _ => Colour::Indexed(index as u8),
    }
}

fn shape_of(shape: GridCursorShape) -> CursorShape {
    match shape {
        GridCursorShape::Block => CursorShape::Block,
        GridCursorShape::HollowBlock => CursorShape::HollowBlock,
        GridCursorShape::Beam => CursorShape::Beam,
        GridCursorShape::Underline => CursorShape::Underline,
        GridCursorShape::Hidden => CursorShape::Hidden,
    }
}

fn modes_of(mode: TermMode) -> Modes {
    let mouse = if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
        Some(MouseTracking::Drags)
    } else if mode.intersects(TermMode::MOUSE_MODE) {
        Some(MouseTracking::Clicks)
    } else {
        None
    };
    Modes {
        app_cursor: mode.contains(TermMode::APP_CURSOR),
        mouse,
        sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
        alt_screen: mode.contains(TermMode::ALT_SCREEN),
        alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        focus_reports: mode.contains(TermMode::FOCUS_IN_OUT),
    }
}

fn side_of(side: CellSide) -> Side {
    match side {
        CellSide::Left => Side::Left,
        CellSide::Right => Side::Right,
    }
}

/// A press starts a selection, or with Shift moves the end of the existing one.
fn press_selection(
    term: &mut Term<Listener>,
    point: Point,
    side: Side,
    clicks: u32,
    modifiers: Modifiers,
) {
    let extends = modifiers.shift() && term.selection.is_some();
    match term.selection.as_mut().filter(|_| extends) {
        Some(selection) => selection.update(point, side),
        None => {
            let kind = match SelectionKind::of_clicks(clicks) {
                SelectionKind::Cells => SelectionType::Simple,
                SelectionKind::Word => SelectionType::Semantic,
                SelectionKind::Lines => SelectionType::Lines,
            };
            term.selection = Some(Selection::new(kind, point, side));
        }
    }
}

/// What a program asks for by colour index: the 256-colour table, then text, background and
/// cursor.
fn queried(index: usize) -> Queried {
    match u8::try_from(index) {
        Ok(index) => Queried::Indexed(index),
        Err(_) if index == NamedColor::Background as usize => Queried::Background,
        Err(_) => Queried::Foreground,
    }
}

/// The emulator's event listener: the session hears what changed, and replies go back to the
/// process. It is called with the emulator locked, so it never locks the emulator.
#[derive(Clone)]
struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => self.0.output_changed(),
            Event::Title(title) => self.0.titled(title),
            Event::ResetTitle => self.0.titled(String::new()),
            Event::ChildExit(status) => self.0.exited(status.code()),
            Event::PtyWrite(text) => self.0.reply(text.into_bytes()),
            // A program querying the background or text colour (Codex does, to adapt) gets the
            // app's colours.
            Event::ColorRequest(index, format) => {
                let colour = self.0.queried_colour(queried(index));
                self.0.reply(
                    format(Rgb {
                        r: colour.r,
                        g: colour.g,
                        b: colour.b,
                    })
                    .into_bytes(),
                );
            }
            Event::TextAreaSizeRequest(format) => {
                self.0
                    .reply(format(window_size(self.0.text_area())).into_bytes());
            }
            Event::CursorBlinkingChange => self.0.changed(),
            _ => {}
        }
    }
}

/// What runs a session's shell: this app, on a pseudo-terminal of its own, or a keeper the
/// app has joined.
enum Process {
    Own(tty::Pty),
    Kept(kept::Kept),
}

/// The app side of a terminal, by which its foreground is known.
#[cfg(unix)]
type AppSide = std::os::fd::RawFd;
/// The shell's process, by which a terminal's foreground is known on Windows
/// (`agent::foreground_group`).
#[cfg(windows)]
type AppSide = i32;

impl Process {
    /// The shell's process.
    fn shell(&self) -> i32 {
        match self {
            #[cfg(unix)]
            Self::Own(pty) => i32::try_from(pty.child().id()).unwrap_or_default(),
            #[cfg(windows)]
            Self::Own(pty) => {
                let id = pty.child_watcher().pid();
                id.map_or(0, |id| id.get().cast_signed())
            }
            Self::Kept(kept) => kept.shell(),
        }
    }

    /// What the terminal's foreground is asked by.
    fn terminal(&self) -> AppSide {
        match self {
            #[cfg(unix)]
            Self::Own(pty) => std::os::fd::AsRawFd::as_raw_fd(pty.file()),
            #[cfg(windows)]
            Self::Own(_) => self.shell(),
            Self::Kept(kept) => kept.terminal(),
        }
    }
}

/// The emulator's process with a tap on its output. The emulator reports a program's title and
/// exit but drops its notifications and the escape sequence Northroom's launch hooks write to
/// report activity. Output is read through the process's own reader (a Unix pty, a keeper's
/// connection, or ConPTY's pipe on Windows) and inspected here on the way. Everything else
/// passes straight through.
struct TappedPty {
    inner: Process,
    /// Which agent the person started in the shell, checked as output is read, and each second
    /// by the thread that watches the foreground.
    agent: Arc<Mutex<crate::terminal::agent::Watch>>,
    /// When it was last checked.
    followed: Option<Instant>,
    shared: Arc<Shared>,
}

impl TappedPty {
    fn new(inner: Process, shared: Arc<Shared>) -> Self {
        Self {
            agent: Arc::new(Mutex::new(crate::terminal::agent::Watch::new(
                inner.shell(),
            ))),
            followed: None,
            inner,
            shared,
        }
    }

    /// Checks which program holds the terminal now and tells the session. Not again within
    /// `FOLLOWED_EVERY`, but for a report in what is read (`reports`), which is the program's own.
    fn follow_agent(&mut self, reports: bool) {
        let lately = |at: Instant| at.elapsed() < FOLLOWED_EVERY;
        if !reports && self.followed.is_some_and(lately) {
            return;
        }
        self.followed = Some(Instant::now());
        look_for_agent(&self.agent, &self.shared, self.inner.terminal(), true);
    }

    /// Reads what the program reports about itself in `output`, tells the session, and does what
    /// an agent's bridge asks of the app.
    fn tap(&mut self, output: &[u8]) {
        let tools = self.hear(output);
        if !tools.is_empty() {
            let shared = Arc::clone(&self.shared);
            crate::sessions::tools::asked(super::Terminal { shared }, tools);
        }
    }

    /// Reads what the program reports about itself in `output` and tells the session. Returns
    /// what an agent's bridge asks of the app in it.
    fn hear(&mut self, output: &[u8]) -> Vec<String> {
        let changes = self
            .shared
            .signals
            .relock()
            .observe(&String::from_utf8_lossy(output));
        let Some(changes) = changes.but_the_title() else {
            return Vec::new();
        };
        // The program that reports may have begun since Windows last listed the programs.
        #[cfg(windows)]
        {
            crate::terminal::agent::list_again();
            self.follow_agent(true);
        }
        self.shared.heard(&changes);
        changes.tools
    }

    /// Reads from whatever runs the shell.
    fn read_process(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        use std::io::Read;
        use tty::EventedReadWrite;
        match &mut self.inner {
            Process::Own(pty) => pty.reader().read(buffer),
            Process::Kept(kept) => kept.read(buffer),
        }
    }
}

impl std::io::Read for TappedPty {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        // While someone starts following the session nothing more is read, so what they are
        // given first and what they are told after meet exactly (`Engine::follow`).
        let shared = Arc::clone(&self.shared);
        let followers = match shared.followers.try_lock() {
            Ok(followers) => followers,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return Err(std::io::ErrorKind::WouldBlock.into()),
        };
        let count = self.read_process(buffer)?;
        followers.tell(&buffer[..count]);
        drop(followers);
        // Check before applying what was read, so an agent's first output is attributed to it,
        // not to the previous program.
        self.follow_agent(buffer[..count].contains(&0x1b));
        self.tap(&buffer[..count]);
        Ok(count)
    }
}

impl std::io::Write for TappedPty {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        use tty::EventedReadWrite;
        match &mut self.inner {
            Process::Own(pty) => pty.writer().write(bytes),
            Process::Kept(kept) => kept.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl tty::EventedReadWrite for TappedPty {
    // The emulator reads and writes through this, which reads from and writes to whatever
    // runs the shell.
    type Reader = Self;
    type Writer = Self;

    unsafe fn register(
        &mut self,
        poller: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> std::io::Result<()> {
        // SAFETY: the process outlives its registration, as the caller promises of `self`.
        unsafe {
            match &mut self.inner {
                Process::Own(pty) => pty.register(poller, interest, mode),
                Process::Kept(kept) => kept.register(poller, interest, mode),
            }
        }
    }

    fn reregister(
        &mut self,
        poller: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> std::io::Result<()> {
        match &mut self.inner {
            Process::Own(pty) => pty.reregister(poller, interest, mode),
            Process::Kept(kept) => kept.reregister(poller, interest, mode),
        }
    }

    fn deregister(&mut self, poller: &Arc<polling::Poller>) -> std::io::Result<()> {
        match &mut self.inner {
            Process::Own(pty) => pty.deregister(poller),
            Process::Kept(kept) => kept.deregister(poller),
        }
    }

    fn reader(&mut self) -> &mut Self {
        self
    }

    fn writer(&mut self) -> &mut Self {
        self
    }
}

impl tty::EventedPty for TappedPty {
    fn next_child_event(&mut self) -> Option<tty::ChildEvent> {
        match &mut self.inner {
            Process::Own(pty) => pty.next_child_event(),
            Process::Kept(kept) => kept.next_child_event(),
        }
    }
}

impl alacritty_terminal::event::OnResize for TappedPty {
    fn on_resize(&mut self, window_size: WindowSize) {
        match &mut self.inner {
            Process::Own(pty) => pty.on_resize(window_size),
            Process::Kept(kept) => kept.on_resize(window_size),
        }
    }
}

/// What starts `launch`'s shell on Windows, the program first.
#[cfg(windows)]
fn program_of(launch: &Launch) -> Vec<String> {
    let arguments = launch.args.iter().skip(1);
    std::iter::once(&launch.file)
        .chain(arguments)
        .cloned()
        .collect()
}

/// What starts `launch`'s shell on macOS and Linux, the program first: the shell gets exactly
/// the launch's environment and nothing from the process that starts it (`env -i` starts
/// empty, sets each variable, then runs the shell).
#[cfg(unix)]
fn program_of(launch: &Launch) -> Vec<String> {
    let mut program = vec!["/usr/bin/env".to_owned(), "-i".to_owned()];
    program.extend(
        launch
            .env
            .iter()
            .map(|(name, value)| format!("{name}={value}")),
    );
    program.push(launch.file.clone());
    program.extend(launch.args.iter().skip(1).cloned());
    program
}

/// The emulator options for the process `launch` describes, on macOS and Linux
/// (`program_of`).
#[cfg(unix)]
fn process_options(launch: &Launch) -> tty::Options {
    let mut program = program_of(launch);
    let arguments = program.split_off(1);
    tty::Options {
        shell: Some(tty::Shell::new(program.remove(0), arguments)),
        working_directory: Some(launch.starts_in()),
        drain_on_exit: false,
        env: std::collections::HashMap::new(),
    }
}

/// On Windows the process runs under ConPTY with this process's environment plus the launch's
/// variables, as a new Windows Terminal tab inherits Explorer's environment
/// (`terminal::launch`).
#[cfg(windows)]
fn process_options(launch: &Launch) -> tty::Options {
    let mut program = program_of(launch);
    let arguments = program.split_off(1);
    tty::Options {
        shell: Some(tty::Shell::new(program.remove(0), arguments)),
        working_directory: Some(launch.starts_in()),
        drain_on_exit: false,
        env: launch.env.iter().cloned().collect(),
        escape_args: true,
    }
}

/// How often a terminal's foreground is checked as its output is read. On a Mac and Linux that
/// is one question to the system, asked each time. On Windows every process is looked through.
const FOLLOWED_EVERY: Duration = if cfg!(windows) {
    Duration::from_millis(250)
} else {
    Duration::ZERO
};

/// How often to check whether something the person started holds the terminal's foreground.
const FOREGROUND_EVERY: Duration = Duration::from_secs(1);

/// How often to check while the shell starts, so what is typed ahead for the person
/// (`Terminal::type_ahead`) appears as the prompt does, not up to a second after it.
const STARTING_EVERY: Duration = Duration::from_millis(10);

/// The longest a shell counts as starting: one that never turns its echo off is then looked at
/// as any other. Windows types nothing ahead, so there none counts as starting.
const STARTING_MOST: Duration = if cfg!(windows) {
    Duration::ZERO
} else {
    Duration::from_secs(5)
};

/// Checks every `FOREGROUND_EVERY` whether something the person started holds the foreground,
/// so a silent program is still noticed; output is also checked as it is read
/// (`TappedPty::follow_agent`). Until the shell first waits at its prompt it checks every
/// `STARTING_EVERY`. Stops once the session or its shell is gone.
fn watch_foreground(pty: &TappedPty, shared: &Arc<Shared>) {
    let process = &pty.inner;
    let shell = process.shell();
    let agent = Arc::clone(&pty.agent);
    let shared = Arc::downgrade(shared);
    #[cfg(windows)]
    let watching = {
        let terminal = process.terminal();
        move || follow_foreground(&shared, &agent, terminal, shell)
    };
    #[cfg(unix)]
    let watching = {
        use std::os::fd::{AsRawFd, BorrowedFd};
        // SAFETY: the process holds its terminal open for as long as it is borrowed here.
        let terminal = unsafe { BorrowedFd::borrow_raw(process.terminal()) };
        let Ok(terminal) = terminal.try_clone_to_owned() else {
            return;
        };
        move || follow_foreground(&shared, &agent, terminal.as_raw_fd(), shell)
    };
    if let Err(error) = std::thread::Builder::new()
        .name("northroom-terminal-foreground".into())
        .spawn(watching)
    {
        eprintln!("terminal\tthe foreground is looked at only as output comes: {error}");
    }
}

/// How long to wait between looks: `STARTING_EVERY` while the shell is `starting`, then
/// `FOREGROUND_EVERY`.
fn foreground_pause(starting: bool) -> Duration {
    if starting {
        STARTING_EVERY
    } else {
        FOREGROUND_EVERY
    }
}

/// Looks at the foreground of the terminal whose app side is `terminal`, with `shell` as the
/// shell's process, again and again (`look_at_foreground`) until the session (`shared`) or its
/// shell is gone. The shell counts as starting until it first waits at its prompt, or
/// `STARTING_MOST` has passed.
fn follow_foreground(
    shared: &std::sync::Weak<Shared>,
    agent: &Mutex<crate::terminal::agent::Watch>,
    terminal: AppSide,
    shell: i32,
) {
    let started = Instant::now();
    let mut starting = !STARTING_MOST.is_zero();
    let mut read_a_password = false;
    loop {
        std::thread::sleep(foreground_pause(starting));
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let seen = look_at_foreground(&shared, agent, terminal, shell);
        if !seen.alive {
            return;
        }
        // Seen on two looks in a row, so a program that turns its echo off for a moment is
        // not taken for one that waits.
        shared.asks_password(seen.reads_a_password && read_a_password);
        read_a_password = seen.reads_a_password;
        // A keeper is given the screen as the shell writes on (`Engine::keep_head`).
        if let Some(engine) = shared.engine() {
            engine.keep_head_if_due(&shared);
        }
        starting = starting && !seen.at_prompt && started.elapsed() < STARTING_MOST;
    }
}

/// Looks which program holds `terminal` and tells the session (`shared`), with the agent it is when
/// that changed. The reader looks before it takes in what it `reads`, and the thread that watches
/// the foreground each second: an agent seen before it had become itself, that then waits for the
/// person, writes nothing more to be found by. They take turns, so neither tells what the other has
/// seen the end of. That an agent has gone is for the reader alone to say, once it has read the
/// last it wrote, and not while the agent runs on behind a program of its own that holds the
/// terminal for a while.
fn look_for_agent(
    watch: &Mutex<crate::terminal::agent::Watch>,
    shared: &Shared,
    terminal: AppSide,
    reads: bool,
) -> Option<i32> {
    use crate::terminal::agent::{arguments_of, folder_of, foreground_group, runs};
    let mut watch = watch.relock();
    let group = foreground_group(terminal)?;
    let busy = !watch.is_shell(group);
    let agent = if reads && !watch.runs_behind(group, runs) {
        watch.look(group, Instant::now(), arguments_of)
    } else if busy {
        watch.find(group, arguments_of).map(Some)
    } else {
        None
    };
    // The folder a newly found agent works in, which its latest conversation is kept for.
    let launched = crate::terminal::activity::Launched {
        arguments: watch.arguments().to_vec(),
        folder: agent.flatten().and_then(|_| folder_of(group)),
    };
    shared.foreground(agent, busy, launched);
    Some(group)
}

/// Nothing holds the terminal of the session (`shared`) any more.
fn let_go(shared: &Shared) {
    shared.foreground(None, false, crate::terminal::activity::Launched::default());
}

/// What one look at a terminal's foreground found.
struct Seen {
    /// Whether the shell is still alive.
    alive: bool,
    /// Whether the shell waits at its prompt.
    at_prompt: bool,
    /// Whether a program the person started holds the terminal and reads a line with the
    /// echo off, as one does that waits for a password (`asks_for_a_password`).
    reads_a_password: bool,
}

/// Records whether something the person started holds the foreground of the terminal whose
/// app side is `terminal`, with `shell` as the shell's process, and sends what was typed ahead
/// once the shell waits at its prompt.
#[cfg(unix)]
fn look_at_foreground(
    shared: &Shared,
    agent: &Mutex<crate::terminal::agent::Watch>,
    terminal: AppSide,
    shell: i32,
) -> Seen {
    // SAFETY: signal 0 only checks that the process exists; nothing is sent.
    let alive = unsafe { libc::kill(shell, 0) } == 0;
    let foreground = alive
        .then(|| look_for_agent(agent, shared, terminal, false))
        .flatten();
    if foreground.is_none() {
        let_go(shared);
    }
    let busy = foreground.is_some_and(|group| group != shell);
    shared.works_in(foreground, shell);
    let line = line_settings(terminal);
    // A shell reading a line at its prompt turns the terminal's echo off to draw it itself.
    let at_prompt = foreground == Some(shell) && !line.is_none_or(echoes);
    shared.send_typed_ahead(at_prompt);
    Seen {
        alive,
        at_prompt,
        reads_a_password: busy && line.is_some_and(asks_for_a_password),
    }
}

/// Records whether something the person started runs in the terminal of `shell`. A console says
/// neither that its shell waits at a prompt nor that a program reads a password.
#[cfg(windows)]
fn look_at_foreground(
    shared: &Shared,
    agent: &Mutex<crate::terminal::agent::Watch>,
    terminal: AppSide,
    shell: i32,
) -> Seen {
    let foreground = look_for_agent(agent, shared, terminal, false);
    if foreground.is_none() {
        let_go(shared);
    }
    shared.works_in(foreground, shell);
    Seen {
        alive: foreground.is_some(),
        at_prompt: false,
        reads_a_password: false,
    }
}

/// The line settings (`c_lflag`) of the terminal whose app side is `terminal`, `None` when
/// they can't be read.
#[cfg(unix)]
fn line_settings(terminal: std::os::fd::RawFd) -> Option<libc::tcflag_t> {
    // SAFETY: an all-zero termios is a valid value for the call to overwrite.
    let mut settings: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: reads the settings of a descriptor the caller holds open into `settings`.
    let read = unsafe { libc::tcgetattr(terminal, &mut settings) } == 0;
    read.then_some(settings.c_lflag)
}

/// Whether a terminal with line settings `line` echoes what is typed, as it does until a shell
/// takes the line itself.
#[cfg(unix)]
fn echoes(line: libc::tcflag_t) -> bool {
    line & libc::ECHO != 0
}

/// Whether a terminal with line settings `line` waits for a password: it reads whole lines
/// and shows nothing of them, as `sudo`, `ssh` and `git` set it to ask for one. A program that
/// takes each key itself (an editor, an agent's own screen, a shell at its prompt) turns line
/// reading off too, so it is not taken for one, as Warp tells them apart.
#[cfg(unix)]
fn asks_for_a_password(line: libc::tcflag_t) -> bool {
    !echoes(line) && line & libc::ICANON != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::index::Line;

    /// An emulator 20 by 4 that has shown `output`, with no process.
    fn showing(output: &str) -> Engine {
        let engine = Engine::new(
            &Shared::for_tests(),
            GridSize {
                columns: 20,
                lines: 4,
            },
        );
        engine.feed(output.as_bytes());
        engine
    }

    #[cfg(unix)]
    #[test]
    fn a_line_read_with_the_echo_off_is_a_password_and_keys_taken_one_by_one_are_not() {
        let typed = libc::ICANON | libc::ECHO | libc::ISIG;
        assert!(echoes(typed));
        assert!(!asks_for_a_password(typed));
        // `sudo` and `ssh` asking for a password.
        assert!(asks_for_a_password(libc::ICANON | libc::ISIG));
        // A shell at its prompt, an editor or an agent's own screen takes each key itself.
        assert!(!asks_for_a_password(libc::ISIG));
        assert!(!asks_for_a_password(0));
    }

    /// `$ claude`, then an agent's screen drawn after `enter` and drawn again after each of
    /// six resizes, cleared first as a program laying itself out again does
    /// (`ESC[H ESC[2J`): how many copies of it the session's text holds, and how many lines
    /// are in the scrollback.
    fn redrawn_on_every_resize(enter: &str) -> (usize, usize) {
        let engine = showing("$ claude\r\n");
        engine.feed(enter.as_bytes());
        let screen = "\x1b[H\x1b[2J> agent box\r\n  status line";
        engine.feed(screen.as_bytes());
        for (columns, lines) in [(20, 3), (20, 4), (16, 4), (20, 4), (20, 6), (20, 4)] {
            engine.resize(TextArea {
                grid: GridSize { columns, lines },
                cell: (8.0, 15.0),
            });
            engine.feed(screen.as_bytes());
        }
        let copies = engine.everything_shown().matches("agent box").count();
        let history = engine.term.lock().grid().history_size();
        (copies, history)
    }

    /// A window, a sidebar or a phone resizes a session, and its program draws its screen
    /// again. On the alternate screen, where full-screen programs and Claude Code's fullscreen
    /// renderer draw, the copies it replaced are gone. On the main screen a full clear keeps
    /// what it cleared in the scrollback, as a shell's `clear` should, so a program that
    /// redrew there this way would leave a copy for each resize (`docs/decisions/open.md`).
    #[test]
    fn a_screen_drawn_again_on_every_resize_leaves_no_copies_on_the_alternate_screen() {
        assert_eq!(redrawn_on_every_resize("\x1b[?1049h"), (1, 0));
        assert_eq!(redrawn_on_every_resize(""), (7, 13));
    }

    #[test]
    fn the_word_at_a_cell_is_whole_across_the_rows_it_wraps_over() {
        // 20 columns: the path runs from the first row onto the second.
        let engine = showing("see src/terminal/engine.rs:12 now\r\nnext");
        let word = engine.word_at(1, 2).expect("a word");
        assert_eq!(word.text, "src/terminal/engine.rs:12");
        assert_eq!(word.cells.first(), Some(&(0, (0, 4))));
        assert_eq!(word.cells.last(), Some(&(24, (1, 8))));
        assert_eq!(
            word.span_of(0..word.text.len()),
            Some(Span {
                from: (0, 4),
                to: (1, 8)
            })
        );
        assert_eq!(engine.word_at(0, 3), None, "the space after `see`");
        assert_eq!(engine.word_at(3, 5), None, "an empty row");
        assert_eq!(engine.word_at(9, 0), None, "past the grid");
        // A wide character is one character of the word, at its first cell.
        let wide = showing("a 日本.md b");
        let word = wide.word_at(0, 3).expect("a word");
        assert_eq!(word.text, "日本.md");
        assert_eq!(
            word.cells
                .iter()
                .map(|(_, cell)| cell.1)
                .collect::<Vec<_>>(),
            [2, 4, 6, 7, 8]
        );
    }

    #[test]
    fn a_link_its_program_wrote_covers_the_cells_it_was_written_over() {
        let engine = showing("go \x1b]8;;https://example.com\x1b\\the site\x1b]8;;\x1b\\ now");
        assert_eq!(
            engine.hyperlink_at(0, 5),
            Some((
                "https://example.com".to_owned(),
                Span {
                    from: (0, 3),
                    to: (0, 10)
                }
            ))
        );
        assert_eq!(engine.hyperlink_at(0, 0), None);
        assert_eq!(engine.hyperlink_at(0, 12), None);
    }

    #[test]
    fn a_find_shows_the_newest_match_first_and_goes_round_both_ways() {
        // Four rows: the first two matches are in the scrollback.
        let engine = showing("Error one\r\nfine\r\nerror two\r\nfine\r\nERROR three\r\nlast");
        assert!(engine.find("error"));
        // The start of the match shown, by its line in the grid (the scrollback's are
        // negative), and how many show.
        let shown = |engine: &Engine| {
            let offset = engine.term.lock().grid().display_offset() as i32;
            let found = engine.found_in_view();
            let shown: Vec<(i32, usize)> = found
                .iter()
                .filter(|found| found.shown)
                .map(|found| (found.span.from.0 - offset, found.span.from.1))
                .collect();
            (found.len(), shown)
        };
        // The newest is shown, in view, with the one above it.
        assert_eq!(shown(&engine), (2, vec![(2, 0)]));
        assert!(engine.find_next(true));
        assert_eq!(shown(&engine).1, [(0, 0)]);
        assert!(engine.find_next(true));
        assert_eq!(shown(&engine).1, [(-2, 0)]);
        assert!(
            engine.term.lock().grid().display_offset() > 0,
            "scrolled back to it"
        );
        // Up past the first, round to the newest; down past the newest, round to the first.
        assert!(engine.find_next(true));
        assert_eq!(shown(&engine).1, [(2, 0)]);
        assert!(engine.find_next(false));
        assert_eq!(shown(&engine).1, [(-2, 0)]);
        // What is typed is found as it is typed, its pattern characters too.
        assert!(!engine.find("err.r"));
        assert!(engine.found_in_view().is_empty());
        assert!(!engine.find(""));
        engine.find("fine");
        engine.find_end();
        assert!(engine.found_in_view().is_empty());
        assert!(!engine.find_next(true));
    }

    fn select(
        engine: &Engine,
        kind: SelectionType,
        from: (i32, usize),
        to: (i32, usize),
    ) -> String {
        let mut selection =
            Selection::new(kind, Point::new(Line(from.0), Column(from.1)), Side::Left);
        selection.update(Point::new(Line(to.0), Column(to.1)), Side::Right);
        engine.term.lock().selection = Some(selection);
        engine.selected_text()
    }

    #[test]
    fn a_tab_shows_as_blanks_and_what_follows_it_keeps_its_cell() {
        let engine = showing("a\tbc");
        let line: Vec<(usize, char)> = engine.read(|cells, _| {
            cells
                .take_while(|cell| cell.line == 0)
                .filter(|cell| cell.column < 10)
                .map(|cell| (cell.column, cell.character))
                .collect()
        });
        assert_eq!(line[1], (1, ' '));
        assert_eq!(line[8], (8, 'b'));
        // Copied, it is still a tab.
        assert!(engine.everything_shown().starts_with("a\tbc"));
    }

    #[test]
    fn a_wide_character_is_one_cell_covering_two() {
        let engine = showing("a日b");
        let line: Vec<(usize, char, bool)> = engine.read(|cells, _| {
            cells
                .take_while(|cell| cell.line == 0)
                .take(3)
                .map(|cell| (cell.column, cell.character, cell.wide))
                .collect()
        });
        assert_eq!(line, [(0, 'a', false), (1, '日', true), (3, 'b', false)]);
    }

    #[test]
    fn a_selection_becomes_its_text() {
        let engine = showing("hello world\r\nsecond 日本 line");
        // Cells, as dragged.
        assert_eq!(
            select(&engine, SelectionType::Simple, (0, 0), (0, 4)),
            "hello"
        );
        // Across the line break.
        assert_eq!(
            select(&engine, SelectionType::Simple, (0, 6), (1, 5)),
            "world\nsecond"
        );
        // A double click takes the word, a triple the line.
        assert_eq!(
            select(&engine, SelectionType::Semantic, (0, 8), (0, 8)),
            "world"
        );
        assert_eq!(
            select(&engine, SelectionType::Lines, (0, 3), (0, 3)),
            "hello world\n"
        );
        // Wide characters come out once each, whichever half the drag ended on.
        assert_eq!(
            select(&engine, SelectionType::Simple, (1, 7), (1, 10)),
            "日本"
        );
        assert_eq!(
            select(&engine, SelectionType::Simple, (1, 7), (1, 9)),
            "日本"
        );
    }

    #[test]
    fn a_right_click_keeps_a_selection_it_is_on_and_else_takes_the_word_there() {
        let engine = showing("hello big world");
        engine.select_for_menu(0, 7);
        assert_eq!(engine.selected_text(), "big");
        select(&engine, SelectionType::Simple, (0, 0), (0, 8));
        engine.select_for_menu(0, 7);
        assert_eq!(engine.selected_text(), "hello big");
        // A blank, and past the last line written: what is selected is not lost.
        engine.select_for_menu(0, 9);
        engine.select_for_menu(3, 0);
        assert_eq!(engine.selected_text(), "hello big");
        engine.select_for_menu(0, 10);
        assert_eq!(engine.selected_text(), "world");
        // Off the grid there is nothing to take.
        engine.select_for_menu(9_999, 9_999);
        assert_eq!(engine.selected_text(), "world");
    }

    #[test]
    fn either_half_selects_a_wide_cell() {
        let range = SelectionRange::new(
            Point::new(Line(0), Column(2)),
            Point::new(Line(0), Column(4)),
            false,
        );
        let at = |column| Point::new(Line(0), Column(column));
        assert!(is_selected(Some(&range), at(2), false));
        // A wide character at column 1 covers column 2.
        assert!(is_selected(Some(&range), at(1), true));
        assert!(!is_selected(Some(&range), at(1), false));
        assert!(!is_selected(None, at(2), false));
    }

    #[test]
    fn cells_carry_the_programs_colours_and_style() {
        let engine = showing("\x1b[1;31mA\x1b[0;2;4mB\x1b[0;7;38;2;1;2;3mC\x1b[0;45mD");
        let cells: Vec<(Colour, Colour, Style)> = engine.read(|cells, _| {
            cells
                .take(4)
                .map(|cell| (cell.foreground, cell.background, cell.style))
                .collect()
        });
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        let dim_underlined = Style {
            dim: true,
            underline: Underline::Single,
            ..Style::default()
        };
        let inverse = Style {
            inverse: true,
            ..Style::default()
        };
        assert_eq!(
            cells,
            [
                (Colour::Indexed(1), Colour::Background, bold),
                (Colour::Foreground, Colour::Background, dim_underlined),
                (
                    Colour::Rgb(Rgb8 { r: 1, g: 2, b: 3 }),
                    Colour::Background,
                    inverse
                ),
                (Colour::Foreground, Colour::Indexed(5), Style::default()),
            ]
        );
        assert_eq!(named_colour(NamedColor::DimRed), Colour::Indexed(1));
        assert_eq!(named_colour(NamedColor::BrightCyan), Colour::Indexed(14));
    }

    #[test]
    fn the_cursor_follows_the_output_and_the_programs_style() {
        let engine = showing("ab\r\nc\x1b[6 q");
        let cursor = engine.read(|_, cursor| cursor);
        assert_eq!(
            cursor,
            Cursor {
                line: 1,
                column: 1,
                shape: CursorShape::Beam,
                blinking: false,
                wide: false,
            }
        );
        let engine = showing("\x1b[?25l");
        assert_eq!(engine.read(|_, cursor| cursor.shape), CursorShape::Hidden);
    }

    #[test]
    fn a_programs_modes_are_read_in_northrooms_terms() {
        let engine = showing("\x1b[?1h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?1004h");
        assert_eq!(
            engine.modes(),
            Modes {
                app_cursor: true,
                mouse: Some(MouseTracking::Drags),
                sgr_mouse: true,
                alt_screen: false,
                // On by default.
                alternate_scroll: true,
                bracketed_paste: true,
                focus_reports: true,
            }
        );
        let engine = showing("\x1b[?1000h\x1b[?1049h");
        let modes = engine.modes();
        assert_eq!(
            (modes.mouse, modes.alt_screen),
            (Some(MouseTracking::Clicks), true)
        );
    }
}
