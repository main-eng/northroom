//! The terminal: a shell process, its emulation, and the frame the shell draws (ADR-0001). One
//! terminal serves every platform; the shell draws its frame with the rest of the window and
//! forwards keys, the mouse and the grid's size.
//!
//! The emulator and the process run behind `engine`, the one module that knows the emulator
//! library. This module owns the session: what the person did to it, what it shows, and when
//! the shell should draw it again (`watch_frames`).

pub mod activity;
pub mod agent;
pub mod cells;
mod engine;
pub mod exit;
pub mod ffi;
pub mod files;
pub mod frame;
pub mod harness;
pub mod input;
pub mod launch;
pub mod links;
pub mod palette;
pub mod paths;
pub mod resume;
pub(crate) mod screen;
pub mod transcript;

use crate::terminal::cells::{GridSize, Modes, Rgb, Scroll};
use crate::terminal::engine::Engine;
use crate::terminal::frame::{CellMetrics, Frame};
use crate::terminal::input::{
    cell_at, encode_key, encode_mouse, paste_bytes, wheel_as_arrows, Key, Modifiers, MouseAction,
    Wheel,
};
use crate::terminal::launch::Launch;
use crate::Relock;
pub use palette::{Palette, Queried};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a blinking cursor stays shown, then hidden.
const BLINK_HALF_PERIOD: Duration = Duration::from_millis(600);

/// How much of a session's state another computer that shows it is given (`Terminal::follow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    /// Its scrollback and its screen.
    Whole,
    /// Its screen alone, which is soon there on a slow link.
    Screen,
}

/// A notch of a mouse wheel moves this many lines.
const WHEEL_NOTCH_LINES: f32 = 3.0;
/// The fewest columns and lines a grid has, however small its view.
const MIN_COLUMNS: usize = 2;
const MIN_LINES: usize = 1;

/// The view a terminal is drawn in: its size in pixels and the cell the shell measured from its
/// font (`frame::CellMetrics::of_font`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSize {
    pub width: u32,
    pub height: u32,
    pub cell: CellMetrics,
}

/// The grid as the process is told it: whole cells, and each cell's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TextArea {
    grid: GridSize,
    cell: (f32, f32),
}

/// The grid that fills `view` in whole cells.
fn grid_size(view: ViewSize) -> GridSize {
    GridSize {
        columns: ((view.width as f32 / view.cell.width).floor() as usize).max(MIN_COLUMNS),
        lines: ((view.height as f32 / view.cell.height).floor() as usize).max(MIN_LINES),
    }
}

/// The callback the shell registered for terminals with something new to draw
/// (`watch_frames`).
static FRAME_CHANGED: OnceLock<extern "C" fn()> = OnceLock::new();

/// Has the shell draw its window again, from any thread, for something a terminal's screen
/// shows that is not the terminal's own frame: the conversation drawn in its place
/// (`sessions::conversation`).
pub(crate) fn draw_again() {
    if let Some(changed) = FRAME_CHANGED.get() {
        changed();
    }
}

/// Registers `changed` to be called, from any thread, when a terminal on screen has something
/// new to draw, so the shell draws its window again. It is called once until the shell takes
/// the terminal's next frame (`Terminal::frame`). Call once at launch.
pub fn watch_frames(changed: extern "C" fn()) {
    let _ = FRAME_CHANGED.set(changed);
}

/// The longest typed-ahead input waits for the shell's prompt before it is sent anyway, for a
/// shell that never turns its echo off.
#[cfg(unix)]
const TYPED_AHEAD_MOST: Duration = Duration::from_secs(5);

struct State {
    /// The session is on screen; it keeps running while it is not.
    shown: bool,
    /// The session's activity, read from what the program reports about itself.
    session: crate::terminal::activity::Session,
    /// The shell has exited, and Return restarts it.
    awaiting: bool,
    /// The terminal has keyboard focus, so its cursor is solid and blinks.
    focused: bool,
    /// When the cursor blink last restarted. It shows from here, so it never vanishes while the
    /// person types.
    blink_from: Instant,
    /// Text an input method is still composing, drawn at the cursor until it is committed.
    composing: String,
    /// The view's cell and the grid that fills it, for mapping the mouse and answering the
    /// program.
    cell: CellMetrics,
    grid: GridSize,
    /// The grid that fills the view here, kept while a phone holds the grid at its own size.
    own_grid: GridSize,
    /// The grid a watching phone fits (`hold_grid`); the view's own when no phone watches.
    held_grid: Option<GridSize>,
    /// The grid was fitted to a view here. False for a session started with no view showing
    /// it, until a view's size reaches it (`fit_unfitted`).
    fitted: bool,
    /// Where the cursor was last drawn, in the view's pixels from its top left.
    cursor_rect: [f32; 4],
    /// Where the pointer rests over the view, in its pixels from the top left, while the keys
    /// that open a link are held: the link there is underlined (`terminal::links`).
    pointed: Option<(f32, f32)>,
    /// The theme's colours, which change while the session runs.
    palette: Palette,
    /// The shell was told there is something new to draw and has not taken a frame since.
    told: bool,
    /// Input held until the shell waits at its prompt (`type_ahead`), and since when.
    #[cfg(unix)]
    typed_ahead: Option<(Vec<u8>, Instant)>,
}

impl State {
    /// Whether someone is watching the session: it is on screen with keyboard focus, which only
    /// happens in the window the person is at. A turn that ends while watched counts as seen.
    fn is_watched(&self) -> bool {
        self.shown && self.focused
    }

    fn text_area(&self) -> TextArea {
        TextArea {
            grid: self.grid,
            cell: (self.cell.width, self.cell.height),
        }
    }
}

/// Mouse interaction in progress.
#[derive(Default)]
struct Pointer {
    wheel: Wheel,
    /// The cell last reported to a mouse-tracking program, so a drag within one cell is reported
    /// once.
    reported: Option<(usize, usize)>,
}

/// What the session, its emulator and the threads behind it share.
struct Shared {
    state: Mutex<State>,
    /// The emulator, until the session stops. Never lock the emulator while holding `state`: the
    /// emulator calls its listener with its own lock held, and the listener takes `state`.
    engine: Mutex<Option<Arc<Engine>>>,
    pointer: Mutex<Pointer>,
    runs: Runs,
    /// Who follows the session's output from another computer (`Terminal::follow`).
    followers: Mutex<engine::Followers>,
    /// What the program reports about itself, read from its output as it comes.
    signals: Mutex<crate::terminal::activity::Signals>,
    /// The program the person started in the foreground, by its name (`Terminal::program`).
    program: Mutex<crate::terminal::agent::Program>,
    /// The folders the session's programs work in now, the foreground one's first: where a
    /// path in its output is looked for (`Terminal::link_at`).
    folders: Mutex<Vec<std::path::PathBuf>>,
    /// The word a link was last looked for in and the file it named, so a pointer resting on
    /// a word looks on disk once (`Terminal::link_at`).
    named_last: Mutex<Option<(String, Option<std::path::PathBuf>)>>,
}

/// What a session shows: a shell on this computer, or a session on another one.
enum Runs {
    /// What the session runs, again when Return restarts it, and the keeper that holds its
    /// shell, if one is to.
    Here(Launch, Option<Keep>),
    There(Arc<dyn Far>),
}

/// The keeper a session's shell runs under, so the shell and the agent in it keep running
/// while the app quits, updates or crashes (ADR-0017): the keeper's program and the socket it
/// listens at, which is the session's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keep {
    pub program: std::path::PathBuf,
    pub socket: std::path::PathBuf,
}

/// A conversation the app draws in its terminal's place, and the folder on this computer its log
/// is kept in, as the bridge keeps it (`northroom_bridge::log::file`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logged {
    pub agent: crate::terminal::agent::Agent,
    pub conversation: String,
    pub keeps_in: std::path::PathBuf,
}

/// What is told how a folder's work is checked, or that nothing checks it.
pub type Checked = Box<dyn FnOnce(Option<crate::sessions::conversation::gap::Checks>) + Send>;

/// A session on another computer, as the terminal showing it here uses it. Its output comes
/// back through `Terminal::heard_far`.
pub trait Far: Send + Sync {
    /// Sends what was typed.
    fn input(&self, bytes: Vec<u8>);
    /// Asks for the session's grid to be `grid`, as the view here is.
    fn fit(&self, grid: GridSize);
    /// Orders the bridge that runs the session's agent there, however many links that takes.
    /// False when the session is no conversation, or that computer is not reached now.
    fn order(&self, _order: &northroom_bridge::order::Order) -> bool {
        false
    }
    /// The conversation the session is, with its log as it is copied here. `None` when it is
    /// none.
    fn logged(&self) -> Option<Logged> {
        None
    }
    /// Where the file or folder at `path` on that computer is here, when it is known that there
    /// is one: that computer is asked, and `notify_changed` tells once it has answered.
    fn find(&self, _path: &Path) -> Option<PathBuf> {
        None
    }
    /// Where the file at `path` on that computer is here to be read. One that is not copied yet
    /// is asked for, and `notify_changed` tells once it is here.
    fn read(&self, _path: &Path) -> Option<PathBuf> {
        None
    }
    /// The person's own folder there.
    fn home(&self) -> Option<PathBuf> {
        None
    }
    /// The folders its programs work in there, as `Shared::folders`, and the one it started in
    /// last.
    fn works_in(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Where the folder it started in is here, or will be.
    fn started_in(&self) -> Option<PathBuf> {
        None
    }
    /// What is in `folder`, which is here, is to be as it is there from now on.
    fn look_in(&self, _folder: &Path) {}
    /// How many times anything kept here of that computer's files changed.
    fn changes(&self) -> u64 {
        0
    }
    /// Tells `then` how the work in the folder the session started in is checked there, once
    /// that computer says. Nothing is told when the link goes before.
    fn checks(&self, _then: Checked) {}
    /// Has the program there read `files`, which are here, as files dropped on its terminal
    /// (`input::reference_text`): each is sent there first unless it is there.
    fn refer(&self, _files: &[PathBuf]) {}
    /// Stops following the session. It keeps running where it is.
    fn leave(&self);
}

impl Shared {
    fn new(runs: Runs, palette: Palette, view: ViewSize) -> Self {
        Self {
            state: Mutex::new(State {
                shown: true,
                session: crate::terminal::activity::Session::default(),
                awaiting: false,
                focused: false,
                blink_from: Instant::now(),
                composing: String::new(),
                cell: view.cell,
                grid: grid_size(view),
                own_grid: grid_size(view),
                held_grid: None,
                fitted: true,
                cursor_rect: [0.0; 4],
                pointed: None,
                palette,
                told: false,
                #[cfg(unix)]
                typed_ahead: None,
            }),
            engine: Mutex::new(None),
            pointer: Mutex::new(Pointer::default()),
            runs,
            followers: Mutex::new(engine::Followers::default()),
            signals: Mutex::new(crate::terminal::activity::Signals::default()),
            program: Mutex::new(crate::terminal::agent::Program::default()),
            folders: Mutex::new(Vec::new()),
            named_last: Mutex::new(None),
        }
    }

    /// A session that runs nothing, for the emulator's tests.
    #[cfg(test)]
    fn for_tests() -> Arc<Self> {
        let launch = Launch {
            file: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: std::path::PathBuf::from("/"),
        };
        let view = ViewSize {
            width: 160,
            height: 60,
            cell: CellMetrics {
                width: 8.0,
                height: 15.0,
                baseline: 11.0,
                stroke: 1.0,
            },
        };
        Arc::new(Self::new(
            Runs::Here(launch, None),
            Palette::on([17, 17, 17], [238, 238, 240], [60, 60, 90]),
            view,
        ))
    }

    fn engine(&self) -> Option<Arc<Engine>> {
        self.engine.relock().clone()
    }

    /// Tells the shell there is something new to draw, once until it takes the next frame.
    fn changed(&self) {
        let tell = {
            let mut state = self.state.relock();
            let tell = state.shown && !state.told;
            state.told |= tell;
            tell
        };
        if let Some(changed) = FRAME_CHANGED.get().filter(|_| tell) {
            changed();
        }
    }

    /// Sends bytes to the process, if one is running, or to the session on another computer.
    fn send(&self, bytes: Vec<u8>) {
        match &self.runs {
            Runs::Here(..) => {
                if let Some(engine) = self.engine() {
                    engine.send(bytes);
                }
            }
            Runs::There(far) => far.input(bytes),
        }
    }

    /// Sends the emulator's own answer to a program's question. A session on another computer
    /// is answered by the emulator there, so the one here stays silent.
    fn reply(&self, bytes: Vec<u8>) {
        if matches!(self.runs, Runs::Here(..)) {
            self.send(bytes);
        }
    }

    /// Starts what the session runs here on `engine`. A session on another computer has
    /// nothing to start: it is running there.
    fn spawn(self: &Arc<Self>, engine: &Engine) {
        let Runs::Here(launch, keep) = &self.runs else {
            return;
        };
        if let Err(error) = engine.spawn(self, launch, keep.as_ref(), self.text_area()) {
            eprintln!("terminal\tthe shell did not start: {error}");
        }
    }

    /// Fits the emulator to `area`, and the process or the session on another computer with it.
    fn fit(&self, area: TextArea) {
        if let Some(engine) = self.engine() {
            engine.resize(area);
        }
        if let Runs::There(far) = &self.runs {
            far.fit(area.grid);
        }
    }

    /// Sends the input held by `Terminal::type_ahead` once the shell waits at its prompt
    /// (`at_prompt`), or once it has waited `TYPED_AHEAD_MOST` regardless.
    #[cfg(unix)]
    fn send_typed_ahead(&self, at_prompt: bool) {
        let due = {
            let mut state = self.state.relock();
            let ready = state
                .typed_ahead
                .as_ref()
                .is_some_and(|(_, since)| at_prompt || since.elapsed() >= TYPED_AHEAD_MOST);
            if ready {
                state.typed_ahead.take().map(|(bytes, _)| bytes)
            } else {
                None
            }
        };
        if let Some(bytes) = due {
            self.send(bytes);
        }
    }

    /// The emulator has new output. A session's first output ends its starting state.
    fn output_changed(&self) {
        self.heard(&crate::terminal::activity::Changes::default());
        self.changed();
    }

    /// The program set its title; empty when it reset it.
    fn titled(&self, title: String) {
        self.heard(&crate::terminal::activity::Changes {
            title: Some(title),
            ..Default::default()
        });
    }

    /// Applies what the program reported about itself. A turn that ends while the session is
    /// on screen counts as seen.
    fn heard(&self, changes: &crate::terminal::activity::Changes) {
        let changed = {
            let mut state = self.state.relock();
            let watched = state.is_watched();
            state.session.observe(changes, watched)
        };
        if changed {
            crate::notify_shown();
        }
    }

    /// Records whether the program in the terminal's foreground waits for a password, which
    /// the session needs the person for (`activity::Session::asks_password`).
    fn asks_password(&self, asks: bool) {
        let changed = self.state.relock().session.asks_password(asks);
        if changed {
            crate::notify_shown();
        }
    }

    /// Notes the folders the program in the `foreground` and the `shell` work in now.
    /// And the program, by its name: a plain shell is named by it, else by its own folder
    /// (`sessions::name_of`), so a change to either redraws its row and tab.
    fn works_in(&self, foreground: Option<i32>, shell: i32) {
        let folders: Vec<std::path::PathBuf> = foreground
            .into_iter()
            .chain((foreground != Some(shell)).then_some(shell))
            .filter_map(crate::terminal::agent::folder_of)
            .map(Into::into)
            .collect();
        // The shell's own folder is the last.
        let moved = self.folders.relock().last() != folders.last();
        *self.folders.relock() = folders;
        let program = foreground.filter(|group| *group != shell);
        let ran = self.program.relock().look(
            program,
            Instant::now(),
            crate::terminal::agent::arguments_of,
        );
        if moved || ran {
            crate::notify_shown();
        }
    }

    /// Records what holds the terminal's foreground: `agent` when the agent changed (`Some(None)`
    /// for none now), how it was `launched`, and whether something the person started holds it
    /// (`busy`).
    fn foreground(
        &self,
        agent: Option<Option<crate::terminal::agent::Agent>>,
        busy: bool,
        launched: crate::terminal::activity::Launched,
    ) {
        let changed = {
            let mut state = self.state.relock();
            let watched = state.is_watched();
            let ran = agent.is_some_and(|agent| state.session.runs(agent, watched));
            if ran {
                // What a new terminal has typed for the person (`resume::started_last`).
                if let Some(Some(agent)) = agent {
                    crate::terminal::resume::started(agent, &launched.arguments);
                }
                state.session.launched(launched);
            }
            let held = state.session.holds(busy);
            ran || held
        };
        if changed {
            crate::notify_shown();
        }
    }

    /// The shell exited with `code` (`None` for a signal): says so under its last output and
    /// waits for Return.
    fn exited(&self, code: Option<i32>) {
        if let Some(engine) = self.engine() {
            engine.ended();
            let notice = crate::terminal::exit::ended_notice(crate::ffi::interface_language());
            engine.feed(notice.as_bytes());
            self.followers.relock().tell(notice.as_bytes());
        }
        {
            let mut state = self.state.relock();
            state.awaiting = true;
            let watched = state.is_watched();
            state.session.runs(None, watched);
            state
                .session
                .ended(crate::terminal::exit::Exit { code }, watched);
        }
        crate::notify_shown();
        self.changed();
    }

    /// The colour a program asked for, from the theme's palette.
    fn queried_colour(&self, queried: Queried) -> Rgb {
        self.state.relock().palette.queried(queried)
    }

    fn text_area(&self) -> TextArea {
        self.state.relock().text_area()
    }
}

pub struct Terminal {
    shared: Arc<Shared>,
}

impl Terminal {
    /// Starts a new session of `launch` on screen in `view`, showing `shown_first` before the
    /// shell's own output (`transcript::shown`; empty for nothing).
    pub fn start(view: ViewSize, launch: Launch, palette: Palette, shown_first: &[u8]) -> Self {
        Self::start_under(view, launch, None, palette, shown_first)
    }

    /// As `start`, with the shell under the keeper `keep` names, when it names one, so the
    /// session outlives the app.
    pub fn start_under(
        view: ViewSize,
        launch: Launch,
        keep: Option<Keep>,
        palette: Palette,
        shown_first: &[u8],
    ) -> Self {
        let shared = Arc::new(Shared::new(Runs::Here(launch, keep), palette, view));
        let engine = Arc::new(Engine::new(&shared, grid_size(view)));
        *shared.engine.relock() = Some(Arc::clone(&engine));
        if !shown_first.is_empty() {
            engine.feed(shown_first);
        }
        shared.spawn(&engine);
        Self { shared }
    }

    /// Shows in `view` the session whose shell the keeper `keep` names still holds, as it is:
    /// its screen and scrollback, what its agent is doing, and its shell taking what is typed.
    /// `None` when no keeper listens there, as after the computer restarted. `launch` is what
    /// Return starts once that shell has ended.
    pub fn rejoin(view: ViewSize, launch: Launch, keep: Keep, palette: Palette) -> Option<Self> {
        let link = northroom_keeper::link::join(&keep.socket).ok()?;
        let shared = Arc::new(Shared::new(Runs::Here(launch, Some(keep)), palette, view));
        let engine = Arc::new(Engine::new(&shared, grid_size(view)));
        *shared.engine.relock() = Some(Arc::clone(&engine));
        let grid = match engine.join(&shared, link) {
            Ok(grid) => grid,
            Err(error) => {
                eprintln!("terminal\tthe session's keeper was not joined: {error}");
                return None;
            }
        };
        // It is shown at the size its program last laid its screen out for, until a view
        // here fits it (`fit_unfitted`).
        if let Some(grid) = grid {
            let mut state = shared.state.relock();
            state.grid = grid;
            state.fitted = false;
        }
        Some(Self { shared })
    }

    /// The app ends without a word, as when it crashes: the session's keeper is told nothing
    /// and runs on with what it has.
    #[cfg(test)]
    fn vanish(self) {
        let engine = self.shared.engine.relock().take();
        if let Some(engine) = engine {
            engine.vanish();
        }
    }

    /// Whether the session outlives the app: a keeper holds its shell.
    pub fn outlives_the_app(&self) -> bool {
        self.shared.engine().is_some_and(|engine| engine.is_kept())
    }

    /// Leaves the session as the app quits. One a keeper holds runs on, and comes back as it
    /// is when the app next starts (`rejoin`); any other ends, as `stop`.
    pub fn leave(self) {
        let engine = self.shared.engine.relock().take();
        if let Some(engine) = engine {
            engine.leave(&self.shared);
        }
        if let Runs::There(far) = &self.shared.runs {
            far.leave();
        }
    }

    /// Shows a session that runs on another computer in `view`: what is typed goes to `far`,
    /// and its output comes in through `heard_far`.
    pub fn of_far(view: ViewSize, far: Arc<dyn Far>, palette: Palette) -> Self {
        let shared = Arc::new(Shared::new(Runs::There(Arc::clone(&far)), palette, view));
        let grid = grid_size(view);
        *shared.engine.relock() = Some(Arc::new(Engine::new(&shared, grid)));
        far.fit(grid);
        Self { shared }
    }

    /// Shows output of the session this terminal follows on another computer.
    pub fn heard_far(&self, bytes: &[u8]) {
        if let Some(engine) = self.shared.engine() {
            engine.feed_on(bytes);
        }
        self.shared.output_changed();
    }

    /// The session this terminal follows on another computer ended there, or can no longer be
    /// reached.
    pub fn far_ended(&self) {
        self.shared.exited(None);
    }

    /// Hands `sink` the bytes that bring a fresh emulator of this size to this session's
    /// state, to this `extent`, then its output as it is read, for another computer that shows
    /// it. `follower` names who follows, for `unfollow`.
    pub fn follow(&self, follower: u64, extent: Extent, sink: engine::Sink) {
        if let Some(engine) = self.shared.engine() {
            engine.follow(&self.shared.followers, follower, extent, sink);
        }
    }

    /// Whether a full-screen program is on its screen, whose state is that screen alone (`follow`).
    pub fn is_full_screen(&self) -> bool {
        self.modes().alt_screen
    }

    /// This same session, to use without holding the list it is kept in.
    pub(crate) fn same(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Whether `other` is this session.
    pub(crate) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    pub fn unfollow(&self, follower: u64) {
        self.shared.followers.relock().leave(follower);
    }

    /// Shows the session in `view` again, after `detach`.
    pub fn attach(&self, view: ViewSize) {
        {
            let mut state = self.shared.state.relock();
            // Opening the terminal counts as seeing where the agent stopped.
            state.session.seen();
            state.shown = true;
            state.told = false;
        }
        self.resize(view);
        self.shared.changed();
    }

    /// The person saw where its agent stopped, on another device.
    pub fn seen(&self) {
        let changed = self.shared.state.relock().session.seen();
        if changed {
            self.shared.changed();
        }
    }

    /// Switches to `palette` from the next frame, when the app theme changes.
    pub fn set_palette(&self, palette: Palette) {
        self.shared.state.relock().palette = palette;
        self.shared.changed();
    }

    /// Takes the session off screen. The process and its screen keep running, so the session is
    /// as it was left when shown again.
    pub fn detach(&self) {
        // An off-screen terminal has no keyboard focus.
        self.focus(false);
        let mut state = self.shared.state.relock();
        state.composing.clear();
        state.shown = false;
    }

    /// Fits the grid to `view`. The emulator and the process hear of it only when the grid or
    /// its cell changed, so a drag that keeps the grid sends nothing.
    pub fn resize(&self, view: ViewSize) {
        let own = grid_size(view);
        let area = {
            let mut state = self.shared.state.relock();
            state.fitted = true;
            state.own_grid = own;
            let grid = state.held_grid.unwrap_or(own);
            if state.grid == grid && state.cell == view.cell {
                return;
            }
            state.grid = grid;
            state.cell = view.cell;
            state.text_area()
        };
        self.shared.fit(area);
        self.shared.changed();
    }

    /// Marks a session started with no view showing it, at a stand-in size: the next view
    /// shown here fits it (`fit_unfitted`).
    pub fn mark_unfitted(&self) {
        self.shared.state.relock().fitted = false;
    }

    /// Fits the grid to `view` unless a view here already fitted it. A session started off
    /// screen takes the size of the first view shown, so its program draws at that size while
    /// still off screen and its tab opens with nothing left to redraw.
    pub fn fit_unfitted(&self, view: ViewSize) {
        if !self.shared.state.relock().fitted {
            self.resize(view);
        }
    }

    /// Holds the grid at `held` while a paired phone watches the session, so its program lays
    /// its screen out for the phone, or with `None` gives the grid back to the view here. The
    /// view keeps drawing the held grid from its top left.
    pub fn hold_grid(&self, held: Option<GridSize>) {
        let area = {
            let mut state = self.shared.state.relock();
            state.held_grid = held;
            let grid = held.unwrap_or(state.own_grid);
            if state.grid == grid {
                return;
            }
            state.grid = grid;
            state.text_area()
        };
        self.shared.fit(area);
        self.shared.changed();
    }

    /// What the session shows now, as a paired phone draws it. `None` once the session stopped.
    pub fn remote_screen(&self) -> Option<crate::remote::screen::Screen> {
        let engine = self.shared.engine()?;
        let (palette, grid) = {
            let state = self.shared.state.relock();
            (state.palette, state.grid)
        };
        Some(
            engine
                .read(|cells, cursor| crate::remote::screen::build(cells, cursor, grid, &palette)),
        )
    }

    /// The frame to draw now, and when to draw again for the cursor's blink. Taking it lets
    /// `watch_frames` call again on the next change.
    pub fn frame(&self) -> Option<(Frame, Option<Duration>)> {
        let engine = self.shared.engine()?;
        let (palette, cell, focused, blink_from, composing, pointed) = {
            let mut state = self.shared.state.relock();
            state.told = false;
            (
                state.palette,
                state.cell,
                state.focused,
                state.blink_from,
                state.composing.clone(),
                state.pointed,
            )
        };
        let into_blink = blink_from.elapsed();
        let half = BLINK_HALF_PERIOD.as_millis();
        let found = engine.found_in_view();
        let view = crate::terminal::frame::View {
            palette,
            cell,
            focused,
            blink_on: (into_blink.as_millis() / half).is_multiple_of(2),
            composing: &composing,
            link: pointed
                .and_then(|(x, y)| self.link_at(x, y))
                .map(|link| link.span),
            found: &found,
        };
        let frame =
            engine.read(|cells, cursor| crate::terminal::frame::build(cells, cursor, &view));
        self.shared.state.relock().cursor_rect = frame.cursor_rect;
        let turn = frame.blinking.then(|| {
            let into = into_blink.as_millis() % half;
            Duration::from_millis((half - into) as u64 + 1)
        });
        Some((frame, turn))
    }

    /// Whether the session's programs run on this computer, where their files are.
    pub fn runs_here(&self) -> bool {
        matches!(self.shared.runs, Runs::Here(..))
    }

    /// The session's activity, for its card and row.
    pub fn activity(&self) -> crate::terminal::activity::Activity {
        self.shared.state.relock().session.activity
    }

    /// The agent the person started in the terminal, when one holds the foreground.
    pub fn agent(&self) -> Option<crate::terminal::agent::Agent> {
        self.shared.state.relock().session.agent
    }

    /// Whether something the person started holds the foreground, so the shell is not at its
    /// prompt. Always false on Windows, where ConPTY exposes no foreground program.
    pub fn busy(&self) -> bool {
        self.shared.state.relock().session.busy
    }

    /// What the program says it is or does (`Session::called`), for the sessions list; empty
    /// until it does.
    pub fn title(&self) -> String {
        self.shared.state.relock().session.called().to_owned()
    }

    /// The program the person started in the foreground, by the name it was started under
    /// (`agent::Program`). `None` at the shell's prompt, and on Windows, where ConPTY exposes
    /// no foreground program.
    pub fn program(&self) -> Option<String> {
        self.shared.program.relock().name().map(str::to_owned)
    }

    /// The folder the session's shell works in now, else the one it started in. `None` for a
    /// session on another computer.
    pub fn folder(&self) -> Option<std::path::PathBuf> {
        let now = self.shared.folders.relock().last().cloned();
        now.or_else(|| match &self.shared.runs {
            Runs::Here(launch, _) => Some(launch.cwd.clone()),
            Runs::There(_) => None,
        })
    }

    /// What the program asks the person, in `language` (`activity::Asked::words`). `None`
    /// unless the session needs them and said what for.
    pub fn question(&self, language: &str) -> Option<String> {
        let state = self.shared.state.relock();
        state.session.asked().map(|asked| asked.words(language))
    }

    /// What the program asks the person, by its kind; `None` as for `question`.
    pub fn asked(&self) -> Option<crate::terminal::activity::Asked> {
        self.shared.state.relock().session.asked().cloned()
    }

    /// What the agent left running in the background as its last turn ended
    /// (`activity::Session::jobs`).
    pub fn jobs(&self) -> Vec<String> {
        self.shared.state.relock().session.jobs().to_vec()
    }

    /// What the agent said as its last turn ended (`activity::Session::said`).
    pub fn said(&self) -> Option<String> {
        let state = self.shared.state.relock();
        state.session.said().map(str::to_owned)
    }

    fn modes(&self) -> Modes {
        self.shared
            .engine()
            .map_or_else(Modes::default, |engine| engine.modes())
    }

    /// Sends typed bytes to the process. Typing scrolls back to the newest output and clears the
    /// selection. After the shell has exited, Return starts it again and nothing else is sent.
    pub fn input(&self, bytes: &[u8]) {
        let (restart, answered) = {
            let mut state = self.shared.state.relock();
            state.session.seen();
            let answered = state.session.typed(bytes);
            state.blink_from = Instant::now();
            let restart = if state.awaiting {
                let restart = bytes.contains(&b'\r');
                if restart {
                    state.awaiting = false;
                    state.session = crate::terminal::activity::Session::default();
                }
                Some(restart)
            } else {
                None
            };
            (restart, answered)
        };
        if answered {
            crate::notify_shown();
        }
        match restart {
            Some(true) => self.restart(),
            Some(false) => {}
            None => {
                if let Some(engine) = self.shared.engine() {
                    engine.typed();
                }
                self.shared.send(bytes.to_vec());
                self.shared.changed();
            }
        }
    }

    /// Starts the shell again after it exited.
    fn restart(&self) {
        let Some(engine) = self.shared.engine() else {
            return;
        };
        self.shared.spawn(&engine);
        crate::notify_shown();
        self.shared.changed();
    }

    /// A non-text key: a named key, or a character with Control or Option held. Shift with Page Up,
    /// Page Down, Home or End scrolls the scrollback instead, unless a full-screen program owns the
    /// screen.
    pub fn key(&self, key: Key, modifiers: Modifiers) {
        let Some(engine) = self.shared.engine() else {
            return;
        };
        let modes = engine.modes();
        if modifiers.shift() && !modes.alt_screen {
            let scroll = match key {
                Key::PageUp => Some(Scroll::PageUp),
                Key::PageDown => Some(Scroll::PageDown),
                Key::Home => Some(Scroll::Top),
                Key::End => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = scroll {
                engine.scroll(scroll);
                self.shared.changed();
                return;
            }
        }
        self.input(&encode_key(key, modifiers, modes));
    }

    /// What opens from `x`, `y` in view pixels from the top-left, if anything does
    /// (`terminal::links`): the link its program wrote there, else a web address in the word
    /// there, else the file or folder the word names, looked for in the folders the session's
    /// programs work in, then the one it started in.
    pub fn link_at(&self, x: f32, y: f32) -> Option<links::Link> {
        let engine = self.shared.engine()?;
        let (cell, grid) = {
            let state = self.shared.state.relock();
            (state.cell, state.grid)
        };
        let at = cell_at(x, y, (cell.width, cell.height), grid.columns);
        let line = usize::try_from(at.line).ok()?;
        if let Some((uri, span)) = engine.hyperlink_at(line, at.column) {
            let files = self.files();
            let target = links::of_hyperlink(&uri, |path| files.find(path))?;
            return Some(links::Link { target, span });
        }
        let word = engine.word_at(line, at.column)?;
        if let Some(bytes) = links::address_in(&word.text) {
            let target = links::Target::Address(word.text[bytes.clone()].to_owned());
            let span = word.span_of(bytes)?;
            return Some(links::Link { target, span });
        }
        let path = self.named_once(&word.text)?;
        let span = word.span_of(paths::bare(&word.text))?;
        Some(links::Link {
            target: links::Target::File(path),
            span,
        })
    }

    /// The file or folder `word` names (`named`), looked for on disk only when it is another
    /// word than the one looked for last.
    fn named_once(&self, word: &str) -> Option<std::path::PathBuf> {
        if let Some((last, named)) = self.shared.named_last.relock().as_ref() {
            if last == word {
                return named.clone();
            }
        }
        let named = self.named(word);
        // Another computer that was asked for it may answer that there is one.
        if named.is_some() || self.runs_here() {
            *self.shared.named_last.relock() = Some((word.to_owned(), named.clone()));
        }
        named
    }

    /// The pointer is at `at` over the view, in its pixels from the top-left, or has left it
    /// (`None`), and `opens` says whether the keys that open a link are held. While they are,
    /// the link under the pointer is underlined. Returns whether a press there opens one.
    pub fn point(&self, at: Option<(f32, f32)>, opens: bool) -> bool {
        let pointed = at.filter(|_| opens);
        let moved = {
            let mut state = self.shared.state.relock();
            std::mem::replace(&mut state.pointed, pointed) != pointed
        };
        if moved {
            self.shared.changed();
        }
        pointed.is_some_and(|(x, y)| self.link_at(x, y).is_some())
    }

    /// Finds `query` in the session's text, the scrollback included, whatever the case of its
    /// letters (⌘F): every match in view is marked, and the newest is shown, brought into view.
    /// False when it is nowhere; an empty `query` stops finding.
    pub fn find(&self, query: &str) -> bool {
        let found = self
            .shared
            .engine()
            .is_some_and(|engine| engine.find(query));
        self.shared.changed();
        found
    }

    /// Shows the match before the one shown (`older`, up the scrollback) or after it, going
    /// round at the ends. False when there is none.
    pub fn find_next(&self, older: bool) -> bool {
        let found = self
            .shared
            .engine()
            .is_some_and(|engine| engine.find_next(older));
        self.shared.changed();
        found
    }

    /// Stops finding: nothing is marked any more.
    pub fn find_end(&self) {
        if let Some(engine) = self.shared.engine() {
            engine.find_end();
        }
        self.shared.changed();
    }

    /// The folder the session was started in: for one on another computer, where it is here.
    pub fn started_in(&self) -> Option<PathBuf> {
        match &self.shared.runs {
            Runs::Here(launch, _) => Some(launch.cwd.clone()),
            Runs::There(far) => far.started_in(),
        }
    }

    /// Whose files its text names.
    pub fn files(&self) -> files::Files {
        match &self.shared.runs {
            Runs::Here(..) => files::Files::default(),
            Runs::There(far) => files::Files::of(Arc::clone(far)),
        }
    }

    /// The folders the session's programs work in now, the foreground one's first, and the one
    /// it started in: paths on its own computer.
    pub fn works_in(&self) -> Vec<PathBuf> {
        match &self.shared.runs {
            Runs::Here(launch, _) => {
                let mut folders = self.shared.folders.relock().clone();
                folders.push(launch.cwd.clone());
                folders
            }
            Runs::There(far) => far.works_in(),
        }
    }

    /// Pastes `paths` as a terminal takes files dropped on it (`input::reference_text`), so its
    /// program reads them as references.
    pub fn refer(&self, paths: &[PathBuf]) {
        match &self.shared.runs {
            Runs::Here(..) => self.paste(&input::reference_text(paths)),
            Runs::There(far) => far.refer(paths),
        }
    }

    /// The file or folder `word` names, if it names one that exists (`link_at`).
    pub fn named(&self, word: &str) -> Option<std::path::PathBuf> {
        let files = self.files();
        let home = files.home();
        paths::named(word, &self.works_in(), home.as_deref(), |path| {
            files.find(path)
        })
    }

    /// A mouse event at `x`, `y` in view pixels from the top-left. `button`: 0 left, 1 middle,
    /// 2 right. `clicks` counts double and triple clicks. A mouse-tracking program gets the event
    /// unless Shift is held; otherwise the left button selects cells, words on a double click, or
    /// lines on a triple click.
    pub fn mouse(
        &self,
        action: MouseAction,
        button: u32,
        x: f32,
        y: f32,
        clicks: u32,
        modifiers: Modifiers,
    ) {
        let Some(engine) = self.shared.engine() else {
            return;
        };
        let (cell, grid) = {
            let state = self.shared.state.relock();
            (state.cell, state.grid)
        };
        let at = cell_at(x, y, (cell.width, cell.height), grid.columns);
        let line = visible_line(grid, at.line);
        let modes = engine.modes();
        if program_has_mouse(modes, modifiers) {
            self.report_mouse(action, button, (at.column, line), modifiers, modes);
            return;
        }
        if button != 0 {
            return;
        }
        engine.select(action, &at, line, clicks, modifiers);
        self.shared.changed();
    }

    /// A right click at `x`, `y` in view pixels, before the text's menu opens: what is selected
    /// stays when it is there, else the word there is selected. False when the click is the
    /// program's (`mouse`), which opens no menu.
    pub fn press_for_menu(&self, x: f32, y: f32, modifiers: Modifiers) -> bool {
        let Some(engine) = self.shared.engine() else {
            return true;
        };
        if program_has_mouse(engine.modes(), modifiers) {
            return false;
        }
        let (cell, grid) = {
            let state = self.shared.state.relock();
            (state.cell, state.grid)
        };
        let at = cell_at(x, y, (cell.width, cell.height), grid.columns);
        engine.select_for_menu(visible_line(grid, at.line), at.column);
        self.shared.changed();
        true
    }

    /// Reports a mouse event at `cell` to a mouse-tracking program; a drag within the last reported
    /// cell is reported once.
    fn report_mouse(
        &self,
        action: MouseAction,
        button: u32,
        cell: (usize, usize),
        modifiers: Modifiers,
        modes: Modes,
    ) {
        let mut pointer = self.shared.pointer.relock();
        if action == MouseAction::Drag && pointer.reported == Some(cell) {
            return;
        }
        pointer.reported = Some(cell);
        if let Some(report) = encode_mouse(action, button, cell.0, cell.1, modifiers, modes) {
            self.shared.send(report);
        }
    }

    /// The wheel or trackpad moved by `delta`: view pixels when `precise` (a trackpad), else wheel
    /// notches; positive is towards older output. `x`, `y` is the pointer position. A
    /// mouse-tracking program gets wheel reports, a full-screen program without tracking gets arrow
    /// keys, and otherwise the scrollback moves.
    pub fn scroll(&self, delta: f32, precise: bool, x: f32, y: f32, modifiers: Modifiers) {
        let cell_height = self.shared.state.relock().cell.height;
        let pixels = if precise {
            delta
        } else {
            delta * WHEEL_NOTCH_LINES * cell_height
        };
        let lines = self
            .shared
            .pointer
            .relock()
            .wheel
            .lines(pixels, cell_height);
        self.scroll_lines_at(lines, x, y, modifiers);
    }

    /// Moves by `lines` as the wheel does, positive towards older output, for a device with no
    /// pointer over this view (a paired phone).
    pub fn scroll_lines(&self, lines: i32) {
        self.scroll_lines_at(lines, 0.0, 0.0, Modifiers::default());
    }

    /// `lines` of wheel movement with the pointer at `x`, `y`.
    fn scroll_lines_at(&self, lines: i32, x: f32, y: f32, modifiers: Modifiers) {
        if lines == 0 {
            return;
        }
        let Some(engine) = self.shared.engine() else {
            return;
        };
        let (cell, grid) = {
            let state = self.shared.state.relock();
            (state.cell, state.grid)
        };
        let modes = engine.modes();
        if program_has_mouse(modes, modifiers) {
            let at = cell_at(x, y, (cell.width, cell.height), grid.columns);
            self.report_wheel(
                lines,
                (at.column, visible_line(grid, at.line)),
                modifiers,
                modes,
            );
        } else if modes.alt_screen && modes.alternate_scroll && !modifiers.shift() {
            self.shared.send(wheel_as_arrows(lines, modes));
        } else {
            engine.scroll(Scroll::Lines(lines));
            self.shared.changed();
        }
    }

    /// Reports `lines` of wheel movement at `cell` to a mouse-tracking program, one report per
    /// line.
    fn report_wheel(&self, lines: i32, cell: (usize, usize), modifiers: Modifiers, modes: Modes) {
        let action = if lines > 0 {
            MouseAction::WheelUp
        } else {
            MouseAction::WheelDown
        };
        if let Some(report) = encode_mouse(action, 0, cell.0, cell.1, modifiers, modes) {
            self.shared
                .send(report.repeat(lines.unsigned_abs() as usize));
        }
    }

    /// Types `bytes` into the shell once it waits at its prompt, not while it is still starting:
    /// input typed sooner is echoed twice, once as it arrives and again as the prompt reads it.
    /// Windows exposes no prompt to wait for, so it is typed at once there.
    pub fn type_ahead(&self, bytes: Vec<u8>) {
        #[cfg(unix)]
        {
            self.shared.state.relock().typed_ahead = Some((bytes, Instant::now()));
        }
        #[cfg(not(unix))]
        self.shared.send(bytes);
    }

    /// The conversation the agent opened since this was last asked (`Session::take_opened`).
    pub fn take_opened(&self) -> Option<String> {
        self.shared.state.relock().session.take_opened()
    }

    /// Whether the agent running here is in `conversation` (`Session::is_in`).
    pub fn holds_conversation(&self, conversation: &str) -> bool {
        self.shared.state.relock().session.is_in(conversation)
    }

    /// Whether the agent running here is run by the app's bridge (`Session::bridged`).
    pub fn bridged(&self) -> bool {
        self.shared.state.relock().session.bridged()
    }

    /// The process of the bridge that runs here, looked at now: what holds the foreground is only
    /// looked at each second. `None` when it is gone or was not seen yet.
    pub(crate) fn bridge(&self) -> Option<i32> {
        let group = self.shared.program.relock().group()?;
        crate::terminal::agent::runs(group).then_some(group)
    }

    /// Orders the bridge that runs this session's agent, by the line it reads from the
    /// session's terminal (`northroom_bridge::order`). False when the session is on another
    /// computer that can't be told now, and when its shell has ended: the line's end would start
    /// the shell again.
    pub fn order(&self, order: &northroom_bridge::order::Order) -> bool {
        match &self.shared.runs {
            Runs::Here(..) if self.shared.state.relock().awaiting => false,
            Runs::Here(..) => {
                self.input(order.line().as_bytes());
                true
            }
            Runs::There(far) => {
                self.shared.state.relock().session.seen();
                far.order(order)
            }
        }
    }

    /// The conversation the app draws in this terminal's place, when the app's bridge runs its
    /// agent, on this computer or on another.
    pub fn drawn(&self) -> Option<Logged> {
        match &self.shared.runs {
            Runs::Here(..) => {
                let state = self.shared.state.relock();
                let held = state
                    .session
                    .bridged()
                    .then(|| state.session.conversation());
                let (agent, conversation) = held.flatten()?;
                Some(Logged {
                    agent,
                    conversation: conversation.to_owned(),
                    keeps_in: crate::paths::get().bridge(),
                })
            }
            Runs::There(far) => far.logged(),
        }
    }

    /// The agent running here and the conversation it is in (`Session::conversation`).
    pub fn conversation(&self) -> Option<(crate::terminal::agent::Agent, String)> {
        let state = self.shared.state.relock();
        let (agent, conversation) = state.session.conversation()?;
        Some((agent, conversation.to_owned()))
    }

    /// The conversation the app's bridge keeps a log of for this session (`Session::logged`).
    pub fn logged(&self) -> Option<String> {
        let state = self.shared.state.relock();
        state.session.logged().map(str::to_owned)
    }

    /// Says which conversation the agent was in at the last quit (`Session::was_in`).
    pub fn was_in(&self, conversation: &str) {
        self.shared.state.relock().session.was_in(conversation);
    }

    /// The command that opens this terminal's agent conversation again after a relaunch
    /// (`activity::Session::resume_command`).
    pub fn resume_command(&self) -> Option<crate::terminal::resume::Resume> {
        self.shared.state.relock().session.resume_command()
    }

    /// The whole session's text, scrollback included, as the app quits (`transcript::keep`).
    pub fn transcript(&self) -> String {
        self.shared
            .engine()
            .map(|engine| engine.everything_shown())
            .unwrap_or_default()
    }

    /// The selected text, or an empty string.
    pub fn copy(&self) -> String {
        self.shared
            .engine()
            .map(|engine| engine.selected_text())
            .unwrap_or_default()
    }

    /// Selects everything, the scrollback included.
    pub fn select_all(&self) {
        if let Some(engine) = self.shared.engine() {
            engine.select_all();
            self.shared.changed();
        }
    }

    /// Pastes text, wrapped in bracketed-paste markers when the program enabled them.
    pub fn paste(&self, text: &str) {
        let bracketed = self.modes().bracketed_paste;
        self.input(&paste_bytes(text, bracketed));
    }

    /// Sets whether the terminal has keyboard focus, notifying a program that asked. Regaining
    /// focus counts as seeing where the agent stopped.
    pub fn focus(&self, focused: bool) {
        let seen = {
            let mut state = self.shared.state.relock();
            if state.focused == focused {
                return;
            }
            state.focused = focused;
            state.blink_from = Instant::now();
            focused && state.session.seen()
        };
        self.shared.changed();
        if seen {
            crate::notify_shown();
        }
        if self.modes().focus_reports {
            self.shared.send(if focused {
                b"\x1b[I".to_vec()
            } else {
                b"\x1b[O".to_vec()
            });
        }
    }

    /// Sets the input method's composing text, shown at the cursor; empty when done.
    pub fn compose(&self, text: &str) {
        {
            let mut state = self.shared.state.relock();
            if state.composing == text {
                return;
            }
            text.clone_into(&mut state.composing);
            state.blink_from = Instant::now();
        }
        self.shared.changed();
    }

    /// The cursor's frame: x, y, width, height in view pixels from the top-left.
    pub fn cursor_rect(&self) -> [f32; 4] {
        self.shared.state.relock().cursor_rect
    }

    /// Ends the session's process. The emulator holds its listener, which holds this session,
    /// so letting go of the emulator breaks the cycle.
    pub fn stop(self) {
        let engine = self.shared.engine.relock().take();
        if let Some(engine) = engine {
            engine.shut_down();
        }
        if let Runs::There(far) = &self.shared.runs {
            far.leave();
        }
    }
}

/// The visible line nearest to `line`, which may be above or below the grid.
fn visible_line(grid: GridSize, line: i32) -> usize {
    line.clamp(0, grid.lines as i32 - 1) as usize
}

/// Whether a mouse-tracking program gets mouse events: yes, unless Shift is held.
fn program_has_mouse(modes: Modes, modifiers: Modifiers) -> bool {
    modes.mouse.is_some() && !modifiers.shift()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: CellMetrics = CellMetrics {
        width: 16.0,
        height: 30.0,
        baseline: 22.0,
        stroke: 2.0,
    };

    /// A shell is named by the program the person started in it, else by its own folder
    /// (`sessions::name_of`): both are noted as the foreground is looked at.
    #[cfg(unix)]
    #[test]
    fn the_foreground_program_and_the_shells_folder_are_noted() {
        use std::os::unix::process::CommandExt;
        let shared = Shared::for_tests();
        let shell = i32::try_from(std::process::id()).expect("a process id");
        let here = std::env::current_dir().expect("the tests' folder");
        shared.works_in(Some(shell), shell);
        assert_eq!(shared.program.relock().name(), None, "at the prompt");
        assert_eq!(shared.folders.relock().last(), Some(&here));
        let mut sleeping = std::process::Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .expect("sleep");
        let group = i32::try_from(sleeping.id()).expect("a process id");
        // The process can be visible before its command line is. Look again as the
        // terminal does while the program starts.
        let named = waits_for(|| {
            shared.works_in(Some(group), shell);
            shared.program.relock().name() == Some("sleep")
        });
        sleeping.kill().expect("stopped");
        sleeping.wait().expect("ended");
        assert!(named, "the foreground program was never named sleep");
        assert_eq!(
            shared.folders.relock().last(),
            Some(&here),
            "the shell's own"
        );
    }

    #[test]
    fn the_grid_fills_the_view_in_whole_cells() {
        let view = |width, height| ViewSize {
            width,
            height,
            cell: CELL,
        };
        assert_eq!(
            grid_size(view(1000, 620)),
            GridSize {
                columns: 62,
                lines: 20
            }
        );
        assert_eq!(
            grid_size(view(1, 1)),
            GridSize {
                columns: MIN_COLUMNS,
                lines: MIN_LINES
            }
        );
    }

    /// Runs a shell session at 800 by 240 px, types `command` once the prompt is drawn, and
    /// returns the text once `answer` appears on its own line, plus the session.
    fn session_answering(command: &[u8], answer: &str) -> (Terminal, String) {
        use crate::terminal::launch::{build_launch, choose_shell};
        let folder = std::env::temp_dir();
        let shell = choose_shell(None);
        let environment: Vec<(String, String)> = std::env::vars().collect();
        let launch = build_launch(&folder, &environment, &shell, &[]);
        let palette = Palette::on([17, 17, 17], [238, 238, 240], [60, 60, 90]);
        let view = ViewSize {
            width: 800,
            height: 240,
            cell: CELL,
        };
        let terminal = Terminal::start(view, launch, palette, &[]);
        let started = Instant::now();
        let mut typed = false;
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let text = terminal
                .shared
                .engine()
                .map(|engine| engine.everything_shown())
                .unwrap_or_default();
            // Typed once the shell has drawn its prompt.
            if !typed && !text.trim().is_empty() {
                terminal.input(command);
                typed = true;
            }
            if has_line(&text, answer) {
                return (terminal, text);
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the shell never answered; typed: {typed}; shown: {text:?}; {}",
                shells_running()
            );
        }
    }

    /// The shells and consoles that run, with the time each has worked: one that hangs as it
    /// starts has worked for none.
    fn shells_running() -> String {
        let listed = std::process::Command::new(if cfg!(windows) { "tasklist" } else { "ps" })
            .args(if cfg!(windows) {
                ["/v", "/nh"]
            } else {
                ["-Ao", "pid,ppid,time,args"]
            })
            .output();
        let listed = listed.map(|listed| String::from_utf8_lossy(&listed.stdout).into_owned());
        let is_one = |line: &&str| {
            let line = line.to_lowercase();
            ["powershell", "pwsh", "conhost", "zsh", "bash"]
                .iter()
                .any(|name| line.contains(name))
        };
        let listed = listed.unwrap_or_default();
        listed.lines().filter(is_one).collect::<Vec<_>>().join("\n")
    }

    /// What is typed ahead for the person shows as the shell's prompt does: the shell is looked
    /// at often while it starts, not once a second.
    #[cfg(unix)]
    #[test]
    fn what_is_typed_ahead_shows_with_the_prompt() {
        use crate::terminal::launch::{build_launch, choose_shell};
        let environment: Vec<(String, String)> = std::env::vars().collect();
        let launch = build_launch(
            &std::env::temp_dir(),
            &environment,
            &choose_shell(None),
            &[],
        );
        let palette = Palette::on([17, 17, 17], [238, 238, 240], [60, 60, 90]);
        let view = ViewSize {
            width: 800,
            height: 240,
            cell: CELL,
        };
        let terminal = Terminal::start(view, launch, palette, &[]);
        terminal.type_ahead(b"northroom-typed-ahead".to_vec());
        let started = Instant::now();
        let mut prompt_at = None;
        loop {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the typed-ahead input never showed"
            );
            std::thread::sleep(Duration::from_millis(5));
            let text = terminal
                .shared
                .engine()
                .map(|engine| engine.everything_shown())
                .unwrap_or_default();
            if prompt_at.is_none() && !text.trim().is_empty() {
                prompt_at = Some(Instant::now());
            }
            if text.contains("northroom-typed-ahead") {
                break;
            }
        }
        let waited = prompt_at.expect("a prompt").elapsed();
        eprintln!(
            "typed ahead {waited:?} after the prompt, {:?} after the start",
            started.elapsed()
        );
        assert!(waited < Duration::from_millis(400), "{waited:?}");
    }

    /// A session runs under the platform's terminal (a pty, or ConPTY on Windows), reads input,
    /// and its frame sets the answer as text on the theme's background.
    #[test]
    fn a_session_runs_and_its_frame_shows_what_it_printed() {
        // Use shell arithmetic, so the answer comes from the shell and not the echoed input.
        let command: &[u8] = if cfg!(windows) {
            b"echo \"northroom-$(6*7)\"\r"
        } else {
            b"echo northroom-$((6*7))\r"
        };
        let (terminal, _) = session_answering(command, "northroom-42");
        let (frame, _) = terminal.frame().expect("a running session has a frame");
        assert_eq!(frame.background, cells::rgb(17, 17, 17));
        assert!(frame.text.contains("northroom-42"), "{}", frame.text);
        // The grid is 800 / 16 by 240 / 30.
        assert_eq!(
            terminal.shared.text_area().grid,
            GridSize {
                columns: 50,
                lines: 8
            }
        );
        terminal.stop();
    }

    /// Waits up to 30 s for `done`, looking every 100 ms; false if it never was.
    #[cfg(unix)]
    fn waits_for(done: impl Fn() -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(30) {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// A program that turns the terminal's echo off and reads a line, as `sudo` and `ssh` do
    /// to ask for a password, makes its session need the person until it has the line.
    #[cfg(unix)]
    #[test]
    fn a_program_asking_for_a_password_needs_the_person_until_it_has_its_line() {
        use crate::terminal::activity::Activity;
        let (terminal, _) = session_answering(
            b"echo northroom-$((6*7)); sh -c 'stty -echo; read secret; stty echo'\r",
            "northroom-42",
        );
        assert!(
            waits_for(|| terminal.activity() == Activity::NeedsYou),
            "the session never needed the person"
        );
        assert_eq!(
            terminal.question("en").as_deref(),
            Some("Asks for a password")
        );
        terminal.input(b"northroom\r");
        assert!(
            waits_for(|| terminal.activity() != Activity::NeedsYou),
            "the session still needs the person once the line was read"
        );
        assert_eq!(terminal.question("en"), None);
        terminal.stop();
    }

    /// With the keys that open links held, the pointer over a path to a file that exists, a web
    /// address or a link its program wrote finds what opens, underlined; over any other word,
    /// or without the keys, nothing.
    #[test]
    fn the_pointer_with_the_link_keys_finds_a_file_an_address_or_a_written_link() {
        use crate::terminal::links::Target;
        let scratch = std::env::temp_dir().join(format!("nr-links-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).expect("folder");
        std::fs::write(scratch.join("notes.md"), "").expect("file");
        let shared = Shared::for_tests();
        *shared.folders.relock() = vec![scratch.clone()];
        let engine = Arc::new(Engine::new(&shared, shared.text_area().grid));
        engine.feed(b"a notes.md:3 nope\r\nhttps://a.io/x).\r\n\x1b]8;;https://b.io\x1b\\site\x1b]8;;\x1b\\");
        *shared.engine.relock() = Some(engine);
        let terminal = Terminal { shared };
        // The tests' cells are 8 by 15 pixels; a cell's middle.
        let at = |line: usize, column: usize| (column as f32 * 8.0 + 4.0, line as f32 * 15.0 + 7.0);
        let link = |line, column| {
            let (x, y) = at(line, column);
            terminal.link_at(x, y)
        };
        let file = link(0, 5).expect("the file");
        assert_eq!(file.target, Target::File(scratch.join("notes.md")));
        assert_eq!((file.span.from, file.span.to), ((0, 2), (0, 11)));
        let address = link(1, 3).expect("the address");
        assert_eq!(address.target, Target::Address("https://a.io/x".to_owned()));
        assert_eq!(address.span.to, (1, 13));
        let written = link(2, 1).expect("the written link");
        assert_eq!(written.target, Target::Address("https://b.io".to_owned()));
        assert_eq!(link(0, 14), None, "a word that names nothing");
        assert_eq!(link(0, 1), None, "a blank");
        // Held over the file, it is underlined: one line ten cells long under its row.
        assert!(!terminal.point(Some(at(0, 5)), false));
        assert!(terminal.point(Some(at(0, 5)), true));
        let (frame, _) = terminal.frame().expect("a frame");
        assert!(frame.pieces.iter().any(|piece| matches!(
            piece,
            frame::Piece::Fill { rect, .. } if rect[0] == 16.0 && rect[2] == 80.0 && rect[3] == 1.0
        )));
        assert!(!terminal.point(None, true));
        std::fs::remove_dir_all(&scratch).expect("removed");
    }

    /// An emulator the size of the tests' session that has read `output`.
    fn emulator_showing(output: &[u8]) -> Engine {
        let shared = Shared::for_tests();
        let engine = Engine::new(&shared, shared.text_area().grid);
        engine.feed(output);
        engine
    }

    /// A fresh emulator given `engine`'s state, as another computer following it is.
    fn following(engine: &Engine) -> Engine {
        let follower = emulator_showing(b"left over from before\r\n");
        give(&follower, &engine.state(Extent::Whole));
        follower
    }

    /// Has `follower` read `state`, which arrives in pieces cut anywhere, a sequence included.
    fn give(follower: &Engine, state: &[u8]) {
        for piece in state.chunks(7) {
            follower.feed_on(piece);
        }
    }

    #[test]
    fn a_followers_emulator_is_brought_to_the_same_text_colours_cursor_and_modes() {
        let output = [
            // More lines than the screen's three, so some are in the scrollback.
            "one\r\ntwo\r\n\x1b[1;31mbold red\x1b[0m plain\r\n",
            // A line longer than the twenty columns runs on without a break.
            "a line that is longer than the screen is wide\r\n",
            "\x1b[38;5;208;48;2;1;2;3mcolours\x1b[0m \x1b[4:3mcurly\x1b[0m 宽 e\u{301}\r\n",
            // Bracketed paste, mouse reports with their modern form, and a hidden steady bar.
            "\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?25l\x1b[6 q",
            "\x1b[32mprompt> \x1b[2;5H",
        ]
        .concat();
        let engine = emulator_showing(output.as_bytes());
        let follower = following(&engine);
        assert_eq!(follower.everything_shown(), engine.everything_shown());
        // Its own state written out again is the same, colours and cursor included.
        assert_eq!(
            String::from_utf8_lossy(&follower.state(Extent::Whole)),
            String::from_utf8_lossy(&engine.state(Extent::Whole))
        );
        assert_eq!(follower.modes(), engine.modes());
        assert!(follower.modes().bracketed_paste && follower.modes().sgr_mouse);
    }

    #[test]
    fn a_follower_of_a_full_screen_program_gets_that_screen() {
        let engine = emulator_showing(b"shell\r\n\x1b[?1049h\x1b[2;3Hprogram\x1b[?1h");
        let follower = following(&engine);
        assert!(follower.modes().alt_screen && follower.modes().app_cursor);
        assert_eq!(follower.everything_shown(), engine.everything_shown());
        assert!(follower.everything_shown().contains("program"));
    }

    #[test]
    fn a_follower_that_fell_behind_is_given_the_screen_without_what_scrolled_off_it() {
        let engine = emulator_showing(b"one\r\ntwo\r\nthree\r\nfour\r\n\x1b[31mfive\r\nsix");
        let follower = emulator_showing(b"old\r\nold\r\nold\r\nold");
        give(&follower, &engine.state(Extent::Screen));
        assert_eq!(
            follower.everything_shown().trim_end(),
            "three\nfour\nfive\nsix"
        );
        assert_eq!(
            String::from_utf8_lossy(&follower.state(Extent::Screen)),
            String::from_utf8_lossy(&engine.state(Extent::Screen))
        );
    }

    /// Output that is skipped may end within an update of the screen that a program holds back
    /// until it is whole. The end never comes, and the terminal stood still, what it was given
    /// to catch up included.
    #[test]
    fn a_follower_cut_off_within_an_update_of_the_screen_shows_the_state_it_is_given() {
        let engine = emulator_showing(b"as it is now");
        for extent in [Extent::Whole, Extent::Screen] {
            let follower = emulator_showing(b"before");
            follower.feed_on(b"\x1b[?2026h\x1b[Hhalf of an upd");
            give(&follower, &engine.state(extent));
            assert_eq!(follower.everything_shown().trim_end(), "as it is now");
        }
    }

    /// What a far session was sent from the terminal showing it. Its test runs a real shell,
    /// which only a Unix check does.
    #[cfg(unix)]
    #[derive(Default)]
    struct FarSent {
        typed: Mutex<Vec<u8>>,
        fitted: Mutex<Vec<GridSize>>,
        left: Mutex<bool>,
    }

    #[cfg(unix)]
    impl Far for FarSent {
        fn input(&self, bytes: Vec<u8>) {
            self.typed.relock().extend(bytes);
        }

        fn fit(&self, grid: GridSize) {
            self.fitted.relock().push(grid);
        }

        fn leave(&self) {
            *self.left.relock() = true;
        }
    }

    #[cfg(unix)]
    fn shown_by(terminal: &Terminal) -> String {
        terminal
            .shared
            .engine()
            .map(|engine| engine.everything_shown())
            .unwrap_or_default()
    }

    /// A real session followed the way another computer follows it: the terminal showing it
    /// starts from its state, shows what it writes next, and types into it.
    #[cfg(unix)]
    #[test]
    fn a_terminal_following_a_session_shows_it_and_types_into_it() {
        let (session, _) = session_answering(b"echo northroom-$((6*7))\r", "northroom-42");
        let view = ViewSize {
            width: 800,
            height: 240,
            cell: CELL,
        };
        let palette = Palette::on([17, 17, 17], [238, 238, 240], [60, 60, 90]);
        let sent = Arc::new(FarSent::default());
        let far: Arc<dyn Far> = sent.clone();
        let terminal = Terminal::of_far(view, far, palette);
        assert_eq!(
            *sent.fitted.relock(),
            [GridSize {
                columns: 50,
                lines: 8
            }]
        );
        let showing = terminal.same();
        let heard = Box::new(move |bytes: &[u8]| showing.heard_far(bytes));
        session.follow(1, Extent::Whole, heard);
        assert_eq!(
            shown_by(&terminal).trim_end(),
            shown_by(&session).trim_end()
        );
        // What is typed here goes to the far session, not to a shell here.
        terminal.input(b"echo northroom-$((7*7))\r");
        let typed = std::mem::take(&mut *sent.typed.relock());
        assert_eq!(typed, b"echo northroom-$((7*7))\r");
        session.input(&typed);
        let started = Instant::now();
        while !shown_by(&terminal)
            .lines()
            .any(|line| line.trim() == "northroom-49")
        {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "{}",
                shown_by(&terminal)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            shown_by(&terminal).trim_end(),
            shown_by(&session).trim_end()
        );
        // Once unfollowed, nothing more arrives; stopping the terminal here leaves the session.
        session.unfollow(1);
        terminal.stop();
        assert!(*sent.left.relock());
        session.stop();
    }

    /// The grid changes only when the view gains or loses a whole cell.
    #[test]
    fn a_resize_within_a_cell_changes_nothing() {
        let shared = Shared::for_tests();
        let terminal = Terminal {
            shared: Arc::clone(&shared),
        };
        let before = shared.text_area();
        let cell = shared.state.relock().cell;
        let view = |width, height| ViewSize {
            width,
            height,
            cell,
        };
        terminal.resize(view(167, 74));
        assert_eq!(shared.text_area(), before);
        terminal.resize(view(168, 75));
        assert_eq!(
            shared.text_area().grid,
            GridSize {
                columns: 21,
                lines: 5
            }
        );
    }

    /// A session started off screen takes the first view's size while still off screen, so its
    /// tab opens with nothing to redraw; once fitted, only its own view resizes it.
    #[test]
    fn a_session_started_off_screen_takes_the_first_views_size() {
        let shared = Shared::for_tests();
        let terminal = Terminal {
            shared: Arc::clone(&shared),
        };
        terminal.detach();
        terminal.mark_unfitted();
        let cell = shared.state.relock().cell;
        let view = |width, height| ViewSize {
            width,
            height,
            cell,
        };
        let first = view(800, 240);
        terminal.fit_unfitted(first);
        assert_eq!(shared.text_area().grid, grid_size(first));
        // Another tab's view, laid out differently, leaves it alone.
        terminal.fit_unfitted(view(400, 120));
        assert_eq!(shared.text_area().grid, grid_size(first));
        assert!(!shared.state.relock().shown);
    }

    /// A Windows session under ConPTY gets the variables the terminal keeps and Northroom's own
    /// (`terminal::launch`). The emulator library then adds the app's other variables, as Zed,
    /// VS Code and Alacritty pass theirs on (DECISIONS.md), so that is not checked here.
    #[cfg(windows)]
    #[test]
    fn a_windows_session_holds_what_is_kept_and_northrooms_own() {
        // The test's own variable, which no other test reads.
        std::env::set_var("LC_NORTHROOM_PROBE", "kept");
        let (terminal, _) = session_answering(
            b"echo \"[$env:LC_NORTHROOM_PROBE][$env:NORTHROOM_TERMINAL]\"\r",
            "[kept][1]",
        );
        terminal.stop();
    }

    #[cfg(unix)]
    #[test]
    fn a_phone_sees_the_screen_and_holds_the_grid_at_its_own_size() {
        let (terminal, _) = session_answering(b"echo northroom-phone\r", "northroom-phone");
        let view = ViewSize {
            width: 800,
            height: 240,
            cell: CELL,
        };
        let screen = terminal
            .remote_screen()
            .expect("a running session has a screen");
        assert_eq!((screen.columns, screen.lines), (50, 8));
        let shows = |text: &str| {
            let screen = terminal.remote_screen().expect("a screen");
            let mut rows = screen.rows.iter();
            rows.any(|row| row.iter().any(|run| run.text.contains(text)))
        };
        assert!(shows("northroom-phone"));

        let phone = GridSize {
            columns: 30,
            lines: 6,
        };
        terminal.hold_grid(Some(phone));
        // The window being resized meanwhile does not take the grid back.
        terminal.resize(view);
        let held = terminal.remote_screen().expect("a screen");
        assert_eq!((held.columns, held.lines), (30, 6));

        terminal.hold_grid(None);
        let own = terminal.remote_screen().expect("a screen");
        assert_eq!((own.columns, own.lines), (50, 8));
        terminal.stop();
    }

    /// Builds programs of the workspace that tests run, and returns the folder they are in: one
    /// of the tests' own, at the same path wherever the outer build puts what it makes.
    fn built_for_tests(what: &[&str]) -> std::path::PathBuf {
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let folder = workspace.join("target/for-tests");
        let built = std::process::Command::new(env!("CARGO"))
            .args(["build", "--locked", "--manifest-path"])
            .arg(workspace.join("Cargo.toml"))
            .args(what)
            .arg("--target-dir")
            .arg(&folder)
            .status()
            .expect("cargo runs");
        assert!(built.success(), "{what:?} did not build");
        folder.join("debug")
    }

    /// The keeper's program, built from its crate once for the tests that run a session
    /// under one.
    fn keeper_program() -> std::path::PathBuf {
        static BUILT: OnceLock<std::path::PathBuf> = OnceLock::new();
        BUILT
            .get_or_init(|| {
                let program = format!("northroom-keeper{}", std::env::consts::EXE_SUFFIX);
                built_for_tests(&["-p", "northroom-keeper"]).join(program)
            })
            .clone()
    }

    /// A session under a keeper of its own, and what starts and finds it again.
    struct KeptSession {
        folder: std::path::PathBuf,
        keep: Keep,
        launch: Launch,
    }

    impl KeptSession {
        const VIEW: ViewSize = ViewSize {
            width: 800,
            height: 240,
            cell: CELL,
        };

        fn new() -> Self {
            use crate::terminal::launch::{build_launch, choose_shell};
            static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let number = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // Short, since a socket's path has little room.
            let folder = match cfg!(windows) {
                true => std::env::temp_dir(),
                false => std::path::PathBuf::from("/tmp"),
            };
            let folder = folder.join(format!("nrt-{}-{number}", std::process::id()));
            let environment: Vec<(String, String)> = std::env::vars().collect();
            Self {
                keep: Keep {
                    program: keeper_program(),
                    socket: folder.join("s.sock"),
                },
                launch: build_launch(
                    &std::env::temp_dir(),
                    &environment,
                    &choose_shell(None),
                    &[],
                ),
                folder,
            }
        }

        fn palette() -> Palette {
            Palette::on([17, 17, 17], [238, 238, 240], [60, 60, 90])
        }

        fn start(&self) -> Terminal {
            let terminal = Terminal::start_under(
                Self::VIEW,
                self.launch.clone(),
                Some(self.keep.clone()),
                Self::palette(),
                &[],
            );
            assert!(terminal.outlives_the_app(), "a keeper holds the session");
            // Typed once the shell has drawn its prompt.
            wait_until(&terminal, |text| !text.trim().is_empty());
            terminal
        }

        fn rejoin(&self) -> Option<Terminal> {
            Terminal::rejoin(
                Self::VIEW,
                self.launch.clone(),
                self.keep.clone(),
                Self::palette(),
            )
        }
    }

    impl Drop for KeptSession {
        fn drop(&mut self) {
            if let Some(left) = self.rejoin() {
                left.stop();
            }
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    /// What an agent asked before the app went away was done then, and what it asked while the
    /// app was away is done once it is back. The answers say that there is no drive here, and
    /// that they came at all is what counts.
    #[cfg(unix)]
    #[test]
    fn what_an_agent_asked_is_done_once_whether_or_not_the_app_was_there() {
        let folder = tempfile::tempdir().expect("folder");
        let at = |name: &str| folder.path().join(name);
        std::os::unix::fs::symlink("/bin/bash", at("northroom-bridge")).expect("a program");
        // It stands in for the bridge: it asks what is put in `ask-1` and `ask-2`, keeps the
        // answers, and says that they came.
        let script = r#"stty -echo
asks() {
  while [ ! -f "ask-$1" ]; do sleep 0.05; done
  printf '\033]6973;northroom;tool=%s\007' "$(cat "ask-$1")"
  echo "asked-$1"
}
echo is-ready
(asks 1; asks 2) &
while IFS= read -r line; do
  case "$line" in
    *'"request":1'*) echo 1 >> heard; printf '\033]6973;northroom;tool-answered=1\007' ;;
    *'"request":2'*) echo 2 >> heard; printf '\033]6973;northroom;tool-answered=2\007' ;;
  esac
done
"#;
        std::fs::write(at("claude-acp"), script).expect("a script");
        let ask = |request: u64| {
            let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let asks = serde_json::json!({
                "request": request,
                "at": since.expect("a time").as_millis() as u64,
                "tool": "unpin_widget",
                "with": { "path": "/none.html" },
            });
            std::fs::write(at("apart"), asks.to_string()).expect("written");
            std::fs::rename(at("apart"), at(&format!("ask-{request}"))).expect("asked");
        };
        let heard = |lines: &str| {
            let until = Instant::now() + Duration::from_secs(20);
            let said = || std::fs::read_to_string(at("heard")).unwrap_or_default();
            while said() != lines && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(said(), lines);
        };
        let kept = KeptSession::new();
        let terminal = kept.start();
        let run = format!(
            "cd '{}' && ./northroom-bridge claude-acp\r",
            folder.path().display()
        );
        terminal.input(run.as_bytes());
        wait_until(&terminal, |text| has_line(text, "is-ready"));
        let until = Instant::now() + Duration::from_secs(10);
        while !(terminal.bridged() && terminal.bridge().is_some()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        ask(1);
        heard("1\n");
        terminal.vanish();
        ask(2);
        std::thread::sleep(Duration::from_millis(500));
        let back = kept.rejoin().expect("its keeper still holds it");
        heard("1\n2\n");
        // Whatever would be done a second time has had the time to be.
        std::thread::sleep(Duration::from_millis(500));
        back.stop();
        heard("1\n2\n");
    }

    /// A program is seen as it takes the terminal, which can be before it is the bridge: a shell's
    /// copy that is yet to become it. One that then reports and waits for the person, as over a
    /// folder nobody trusts yet, writes nothing more to be seen by.
    #[cfg(unix)]
    #[test]
    fn a_bridge_that_says_one_thing_and_waits_is_seen() {
        for works_first in ["0.05", "3.5"] {
            let (_kept, terminal, _folder) = quiet_bridge(works_first, "read -r line");
            assert_eq!(terminal.logged().as_deref(), Some("one"), "{works_first}");
            assert!(terminal.bridged());
            terminal.stop();
        }
    }

    /// A program the agent runs holds the terminal for a while and gives it back, as a job of a
    /// shell does: the agent runs on, and its conversation is known all along.
    #[cfg(unix)]
    #[test]
    fn a_program_the_agent_runs_that_holds_the_terminal_does_not_end_the_agent() {
        let runs = "until [ -e go ]; do sleep 0.05; done; bash -c 'set -m; bash job'; read -r line";
        let (_kept, terminal, folder) = quiet_bridge("0.05", runs);
        assert!(terminal.bridged());
        let exists = |name: &str| folder.path().join(name).exists();
        let holds = "[ $(ps -o tpgid= -p $$) = $$ ] && : > held; echo writes; sleep 1.5; : > done";
        for (name, says) in [("job", holds), ("go", "")] {
            std::fs::write(folder.path().join(name), says).expect("a file");
        }
        let until = Instant::now() + Duration::from_secs(10);
        while !exists("done") && Instant::now() < until {
            assert_eq!(terminal.logged().as_deref(), Some("one"));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(exists("held"), "nothing held the terminal");
        assert!(terminal.bridged());
        terminal.stop();
    }

    /// A session with a stand-in for the bridge, started by a script that works for
    /// `works_first` seconds before it becomes the bridge. It says which conversation it is in,
    /// then runs `then`. Returns once it is known, or after ten seconds.
    #[cfg(unix)]
    fn quiet_bridge(works_first: &str, then: &str) -> (KeptSession, Terminal, tempfile::TempDir) {
        let folder = tempfile::tempdir().expect("folder");
        let at = |name: &str| folder.path().join(name);
        std::os::unix::fs::symlink("/bin/bash", at("northroom-bridge")).expect("a program");
        let script = format!("printf '\\033]6973;northroom;session=one\\007'; {then}");
        std::fs::write(at("claude-acp"), script).expect("a script");
        let kept = KeptSession::new();
        let terminal = kept.start();
        let run = format!(
            "cd '{}' && bash -c 'echo is-ready; sleep {works_first}; exec ./northroom-bridge claude-acp'\r",
            folder.path().display()
        );
        terminal.input(run.as_bytes());
        wait_until(&terminal, |text| has_line(text, "is-ready"));
        let until = Instant::now() + Duration::from_secs(10);
        while terminal.logged().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        (kept, terminal, folder)
    }

    /// The bridge's program, built from its crate once, with the stand-in agent its own tests
    /// run.
    fn bridge_and_stand_in() -> [std::path::PathBuf; 2] {
        let folder = built_for_tests(&[
            "-p",
            "northroom-bridge",
            "--bins",
            "--example",
            "stand-in-agent",
        ]);
        let whole = northroom_bridge::resolved(&folder);
        let program = |name: &str| whole.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        [
            program(northroom_bridge::PROGRAM),
            whole
                .join("examples")
                .join(format!("stand-in-agent{}", std::env::consts::EXE_SUFFIX)),
        ]
    }

    /// The bridge started by the person's own shell, in a session: it is known for the agent it
    /// runs, says through the terminal which conversation it is in, and hears through it what
    /// the person said, letter for letter. When it stops, the shell is there again.
    #[test]
    fn a_session_s_shell_runs_the_bridge_and_both_are_heard() {
        use crate::terminal::launch::{ShellKind, HOST_SHELL};
        use northroom_bridge::order::Order;
        let [bridge, stand_in] = bridge_and_stand_in();
        let folder = tempfile::Builder::new()
            .prefix("it's here ")
            .tempdir()
            .expect("folder");
        let keeps_in = northroom_bridge::resolved(folder.path());
        let runners = keeps_in.join("bin");
        std::fs::create_dir(&runners).expect("bin");
        let registry = serde_json::json!({ "agents": [{ "id": "claude-acp", "name": "Stand-in",
            "version": "1.0.0", "distribution": { "npx": {
                "package": "@agentclientprotocol/claude-agent-acp@1.0.0" } } }] });
        std::fs::write(keeps_in.join("registry.json"), registry.to_string()).expect("registry");
        // The version npm was asked about, so that it is not asked here.
        let programs = keeps_in.join("programs");
        std::fs::create_dir(&programs).expect("programs");
        std::fs::write(programs.join("claude-acp.version"), "1.0.0").expect("version");
        let quoted = |path: &std::path::Path| HOST_SHELL.quoted(&path.to_string_lossy());
        // The runner in npm's place, which the bridge finds on the session's `PATH`.
        let finds = match HOST_SHELL {
            ShellKind::Posix => {
                let script = format!("#!/bin/sh\nshift 2\nexec {} \"$@\"\n", quoted(&stand_in));
                // Written and made runnable by a program of its own (see the bridge's tests).
                let written = std::process::Command::new("/bin/sh")
                    .args(["-c", r#"printf %s "$1" > "$0" && chmod 755 "$0""#])
                    .arg(runners.join("npx"))
                    .arg(script)
                    .status();
                assert!(written.expect("a shell").success());
                format!("export PATH={}:\"$PATH\"", quoted(&runners))
            }
            ShellKind::PowerShell => {
                let script = format!(
                    "@echo off\r\n\"{}\" %3 %4 %5 %6 %7 %8 %9\r\n",
                    stand_in.display()
                );
                std::fs::write(runners.join("npx.cmd"), script).expect("the runner");
                format!("$env:PATH = {} + ';' + $env:PATH", quoted(&runners))
            }
        };
        let run = HOST_SHELL.starting(&format!(
            "{} claude-acp {} {}",
            quoted(&bridge),
            northroom_bridge::KEEPS_IN,
            quoted(&keeps_in)
        ));
        let (terminal, _) = session_answering(b"echo is-ready\r", "is-ready");
        terminal.input(format!("{finds}; {run}\r").as_bytes());

        let until = Instant::now() + Duration::from_secs(60);
        let log = || {
            let log = northroom_bridge::log::file(&keeps_in, &terminal.logged()?);
            std::fs::read_to_string(log).ok()
        };
        let waits = |for_what: &str, there: &dyn Fn() -> bool| {
            while !there() {
                let told = || {
                    let seen = terminal.shared.program.relock().group();
                    let kept = (terminal.bridged(), terminal.logged());
                    let log = log().unwrap_or_default();
                    (seen, kept, terminal.transcript(), log)
                };
                assert!(Instant::now() < until, "no {for_what}: {:#?}", told());
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        waits("bridge", &|| {
            terminal.bridged() && terminal.bridge().is_some()
        });
        waits("conversation", &|| terminal.logged().is_some());
        for text in [
            "Hello",
            "Sort the re\u{e7}us: 12 \u{20ac}, \u{65e5}\u{672c} \u{1f9fe}",
        ] {
            let say = Order::Say {
                text: text.to_owned(),
                files: Vec::new(),
            };
            terminal.input(say.line().as_bytes());
            let answer = format!("You said: {text}");
            waits(&answer, &|| log().is_some_and(|log| log.contains(&answer)));
        }

        // The process it is taken for is the bridge: ended, the shell has the terminal again.
        let number = terminal.bridge().expect("it runs").to_string();
        let mut ends = if cfg!(windows) {
            let mut ends = std::process::Command::new("taskkill");
            ends.args(["/f", "/pid"]);
            ends
        } else {
            std::process::Command::new("kill")
        };
        assert!(ends.arg(number).status().expect("asked").success());
        waits("shell", &|| {
            terminal.shared.program.relock().group().is_none()
        });
        terminal.stop();
    }

    #[test]
    fn an_order_to_a_session_whose_shell_ended_starts_nothing() {
        let (terminal, _) = session_answering(b"echo is-ready\r", "is-ready");
        terminal.input(b"exit\r");
        let awaiting = || terminal.shared.state.relock().awaiting;
        let until = Instant::now() + Duration::from_secs(20);
        while !awaiting() {
            assert!(
                Instant::now() < until,
                "it goes on: {}",
                terminal.transcript()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!terminal.order(&northroom_bridge::order::Order::Stop));
        assert!(awaiting());
        terminal.stop();
    }

    /// Waits until what `terminal` shows passes `shows`, and returns it.
    fn wait_until(terminal: &Terminal, shows: impl Fn(&str) -> bool) -> String {
        let started = Instant::now();
        loop {
            let text = terminal.transcript();
            if shows(&text) {
                return text;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "never shown: {text}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Whether `text` has `line` on a line of its own. Windows' console sometimes fills the row
    /// above with spaces up to its end, and the two are then read as one line: what follows the
    /// spaces counts too.
    fn has_line(text: &str, line: &str) -> bool {
        let mut lines = text.lines();
        lines.any(|each| each.trim().rsplit("  ").next() == Some(line))
    }

    #[test]
    fn a_kept_session_runs_on_when_the_app_leaves_and_comes_back_as_it_was() {
        let kept = KeptSession::new();
        let terminal = kept.start();
        let types = |posix: &str, powershell: &str| match cfg!(windows) {
            true => format!("{powershell}\r").into_bytes(),
            false => format!("{posix}\r").into_bytes(),
        };
        terminal.input(&types(
            "echo kept-$((20+3)); sleep 2; echo later-$((30+4))",
            "echo \"kept-$(20+3)\"; sleep 2; echo \"later-$(30+4)\"",
        ));
        wait_until(&terminal, |text| has_line(text, "kept-23"));
        // The app quits while the shell is still at work.
        terminal.leave();
        std::thread::sleep(Duration::from_millis(2500));
        let back = kept.rejoin().expect("its keeper still holds it");
        assert!(back.outlives_the_app());
        // What it showed before the app left, and what it wrote with no app there.
        let text = wait_until(&back, |text| has_line(text, "later-34"));
        assert!(has_line(&text, "kept-23"), "{text}");
        // The same shell takes what is typed.
        back.input(&types("echo back-$((40+5))", "echo \"back-$(40+5)\""));
        wait_until(&back, |text| has_line(text, "back-45"));
        // An app that crashes says nothing to the keeper, and its session comes back too.
        back.vanish();
        let back = kept.rejoin().expect("its keeper still holds it");
        assert!(has_line(&back.transcript(), "back-45"));
        // Ending it ends its shell and its keeper: nothing is left to rejoin.
        back.stop();
        let started = Instant::now();
        while kept.keep.socket.exists() {
            assert!(started.elapsed() < Duration::from_secs(30), "never ended");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(kept.rejoin().is_none());
    }

    #[test]
    fn a_rejoined_session_knows_what_its_program_reported_and_is_called() {
        use crate::terminal::activity::Activity;
        let kept = KeptSession::new();
        let terminal = kept.start();
        // Keep the simulated program in the foreground through rejoin. A new
        // shell prompt can replace its window title with the working directory.
        let reports: &[u8] = if cfg!(windows) {
            b"$e = [char]27; $b = [char]7; Write-Host \"$e]6973;northroom;session=3f2a$b$e]6973;northroom;opened=3f2a$b$e]6973;northroom;activity=working$b$e]2;my task$b\"; echo \"said-$(1+1)\"; $held = Read-Host\r"
        } else {
            b"printf '\\033]6973;northroom;session=3f2a\\007\\033]6973;northroom;opened=3f2a\\007\\033]6973;northroom;activity=working\\007\\033]2;my task\\007'; echo said-$((1+1)); read -r held\r"
        };
        terminal.input(reports);
        wait_until(&terminal, |text| has_line(text, "said-2"));
        let started = Instant::now();
        while terminal.activity() != Activity::Working {
            assert!(started.elapsed() < Duration::from_secs(30), "never working");
            std::thread::sleep(Duration::from_millis(50));
        }
        terminal.leave();
        let back = kept.rejoin().expect("its keeper still holds it");
        assert_eq!(back.activity(), Activity::Working);
        assert_eq!(back.title(), "my task");
        // A conversation opened before the app left is not opened again, and one no agent is in is
        // not held: either would end a session at the next launch (`merge_reopened`).
        assert_eq!(back.take_opened(), None);
        assert!(!back.holds_conversation("3f2a"));
        back.stop();
    }

    #[cfg(unix)]
    #[test]
    fn a_session_whose_app_crashed_comes_back_and_old_questions_are_not_answered_again() {
        let kept = KeptSession::new();
        let terminal = kept.start();
        // A program asks the terminal what it is; the emulator answers it then and there.
        // The program reads the five bytes of the answer itself, so none reach the prompt.
        terminal.input(
            b"sh -c \"stty raw -echo; printf '\\033[c'; dd bs=1 count=5 >/dev/null 2>&1; stty sane\"; echo asked-$((2+2))\r",
        );
        wait_until(&terminal, |text| has_line(text, "asked-4"));
        terminal.vanish();
        let back = kept.rejoin().expect("its keeper still holds it");
        let text = wait_until(&back, |text| has_line(text, "asked-4"));
        // Shown the question again, the emulator stays silent: an answer now would be typed
        // into the shell's prompt.
        std::thread::sleep(Duration::from_millis(500));
        back.input(b"echo clean-$((3+3))\r");
        let after = wait_until(&back, |text| has_line(text, "clean-6"));
        let new = &after[text.len().min(after.len())..];
        // An answer would be typed in before the command. The prompt after its output names the
        // machine, and a machine's name can hold "6c" itself (a runner's `…-6ccefe037e8c`).
        let new = new
            .find("clean-6")
            .map_or(new, |at| &new[..at + "clean-6".len()]);
        assert!(!new.contains("6c"), "{new}");
        back.stop();
    }
}
