//! The boundary every shell uses (ADR-0001): commands in, view state out. Pixels
//! never cross it: a shell passes a native layer and the core draws.
//!
//! Strings the core hands out are borrowed UTF-8, not NUL-terminated, valid until the call that
//! documents otherwise.

use crate::columns::{Arrival, Arrivals, Columns, HandedOn, Opening};
use crate::places;
use crate::preview::Preview;
use crate::sessions::open::Session;
use crate::settings::appearance::hands::{Hands, Rest};
use crate::terminal::launch::{build_launch, choose_shell, runs_first, Elsewhere, HOST_SHELL};
use crate::terminal::{Palette, Terminal};
use crate::theme::{derive, oklch_to_srgb8, Appearance, Mode, Token};
use crate::workspace::{EntryKind, Workspace};
use crate::Relock;
use crate::{app, start};
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};

/// Borrowed UTF-8 text.
#[repr(C)]
pub struct NrText {
    pub bytes: *const u8,
    pub length: usize,
}

impl NrText {
    pub(crate) fn borrowing(text: &str) -> Self {
        Self {
            bytes: text.as_ptr(),
            length: text.len(),
        }
    }

    /// Lends `text` from `slot`, which holds it until the slot's next text. Text lent through a
    /// function's own slot stays valid until that function lends again.
    pub(crate) fn lend_into(slot: &'static std::sync::Mutex<String>, text: String) -> Self {
        let mut lent = slot.relock();
        *lent = text;
        Self::borrowing(&lent)
    }

    /// Copies the text. An empty text may have a null `bytes`, and reads as an empty string.
    ///
    /// # Safety
    /// Unless `length` is 0, `bytes` must point to `length` bytes that are alive now.
    pub unsafe fn to_owned_string(&self) -> String {
        if self.length == 0 {
            return String::new();
        }
        // SAFETY: the caller passes `length` live bytes at `bytes`.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(self.bytes, self.length) })
            .into_owned()
    }
}

// MARK: Baselines

/// Where a line of a browser's own media controls puts its baseline, for a face of `family`
/// (`baseline::controls`).
///
/// # Safety
/// `family` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_baseline(
    top: f64,
    line_height: f64,
    ascent: f64,
    descent: f64,
    family: *const c_char,
    scale: f64,
) -> f64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let family = unsafe { text_of(family) };
    crate::text::baseline::controls(top, line_height, ascent, descent, &family, scale)
}

/// How far below a line's top the open page sets its baseline (`baseline::page`).
#[no_mangle]
pub extern "C" fn nr_page_baseline(line_height: f64, ascent: f64, descent: f64) -> f64 {
    crate::text::baseline::page(line_height, ascent, descent)
}

// MARK: Wheels

/// Wheel travel in points, as from a trackpad.
pub const NR_WHEEL_POINTS: u32 = 0;
/// Wheel travel in clicks, as from a mouse wheel that turns in steps.
pub const NR_WHEEL_CLICKS: u32 = 3;

// MARK: Keys

/// ⌘ held, as a bit of a `held` mask. Every view and a check's steps use these bits.
pub const NR_HELD_COMMAND: u32 = 1;
/// Control held.
pub const NR_HELD_CONTROL: u32 = 2;
/// ⌥ held.
pub const NR_HELD_OPTION: u32 = 4;
/// ⇧ held.
pub const NR_HELD_SHIFT: u32 = 8;

/// A key with no character of its own, as every view and a check's steps name it. A shell
/// maps its platform's key codes to these with one table; keypad Enter is `Return`. Any other
/// key is `Other`, and what it types is in `NrKeyPress`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrKey {
    Other,
    Return,
    Tab,
    Space,
    Escape,
    /// The key above Return.
    Backspace,
    /// The forward delete key.
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// Insert, the Help key on a Mac keyboard.
    Insert,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

impl NrKey {
    /// F1 to F12 by number.
    pub const FUNCTIONS: [Self; 12] = [
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
    ];

    /// The number of a function key, 1 to 12.
    pub fn function(self) -> Option<u8> {
        Self::FUNCTIONS
            .iter()
            .position(|key| *key == self)
            .map(|index| index as u8 + 1)
    }
}

/// A key press. `key` names a key with no character of its own. `character` is what it types
/// without ⌘ or Control (0 for none). `letter` is the letter or digit at that place on the US
/// layout, whatever the actual layout (0 for none), because the page's shortcuts go by place.
/// `held` is the `NR_HELD_*` mask.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NrKeyPress {
    pub key: NrKey,
    pub character: u32,
    pub letter: u32,
    pub held: u32,
}

impl NrKeyPress {
    /// `key` with nothing held.
    pub const fn named(key: NrKey) -> Self {
        Self {
            key,
            character: 0,
            letter: 0,
            held: 0,
        }
    }

    pub fn shift(self) -> bool {
        self.held & NR_HELD_SHIFT != 0
    }

    /// Whether ⌘, Control or ⌥ is held.
    pub fn modified(self) -> bool {
        self.held & (NR_HELD_COMMAND | NR_HELD_CONTROL | NR_HELD_OPTION) != 0
    }

    /// What it types, for a key with no name.
    pub fn typed(self) -> Option<char> {
        if self.key != NrKey::Other || self.character == 0 {
            return None;
        }
        char::from_u32(self.character)
    }

    /// The US layout's letter or digit of a key with no name, in lower case.
    pub fn letter(self) -> Option<char> {
        if self.key != NrKey::Other || self.letter == 0 {
            return None;
        }
        char::from_u32(self.letter).map(|letter| letter.to_ascii_lowercase())
    }
}

#[repr(C)]
pub struct NrPreviewInfo {
    pub duration_seconds: f64,
    pub position_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub playing: bool,
    pub hdr: bool,
    pub ready: bool,
    /// Playback reached the end and stopped.
    pub ended: bool,
    pub has_audio: bool,
    pub muted: bool,
    pub volume: f32,
    /// The picture fills the screen (`Preview::ask_fullscreen`).
    pub fullscreen: bool,
    /// How fast it plays: 1 is the file's own speed.
    pub rate: f64,
    /// It has played since the file was opened.
    pub has_played: bool,
    /// Sound output should run because a file with sound is playing
    /// (`PreviewInfo::output_wanted`).
    pub output_wanted: bool,
}

/// Starts the core.
#[no_mangle]
pub extern "C" fn nr_app_start() {
    start();
}

/// Shows the preview on `layer`, a `CAMetalLayer` sized `width` × `height` pixels. The shell
/// keeps the layer alive until `nr_preview_stop` returns. Off a Mac `layer` is null: the
/// preview presents into a picture that size, which the shell draws (`nr_preview_picture`).
///
/// # Safety
/// On a Mac `layer` must be a live `CAMetalLayer`.
#[no_mangle]
pub unsafe extern "C" fn nr_preview_attach(layer: *mut c_void, width: u32, height: u32) {
    with_preview(|preview| preview.attach(layer, width, height));
}

/// The preview's last presented frame off a Mac (`preview::Picture`): `width` × `height` BGRA
/// pixels in sRGB, row by row, with its frame number.
#[cfg(not(target_os = "macos"))]
#[repr(C)]
pub struct NrPreviewPicture {
    pub width: u32,
    pub height: u32,
    pub number: u64,
    pub bgra: *const u8,
}

/// Fills `out` with the preview's frame last presented, off a Mac; false before the first. The
/// pixels are lent until the next call.
///
/// # Safety
/// `out` must point to writable storage for one `NrPreviewPicture`.
#[cfg(not(target_os = "macos"))]
#[no_mangle]
pub unsafe extern "C" fn nr_preview_picture(out: *mut NrPreviewPicture) -> bool {
    static LENT: std::sync::Mutex<Option<std::sync::Arc<crate::preview::Picture>>> =
        std::sync::Mutex::new(None);
    let Some(picture) = with_preview(crate::preview::Preview::picture).flatten() else {
        return false;
    };
    // SAFETY: the caller passes storage for one picture.
    unsafe {
        out.write(NrPreviewPicture {
            width: picture.width,
            height: picture.height,
            number: picture.number,
            bgra: picture.bgra.as_ptr(),
        });
    }
    *LENT.relock() = Some(picture);
    true
}

/// The last number a file opened in the preview took; each takes the next.
static PREVIEW_OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The number of the file the preview holds; 0 when it holds none.
static PREVIEW_HELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The number of the file a page's player woke into the preview; 0 when none is awake.
static PAGE_PREVIEW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Puts what `start` opens in the preview, in place of whatever it held, and returns the
/// number its opener closes it by (`nr_preview_close`).
fn hold_preview(start: impl FnOnce() -> Preview) -> u64 {
    use std::sync::atomic::Ordering;
    nr_preview_stop();
    let preview = start();
    let number = PREVIEW_OPENED.fetch_add(1, Ordering::Relaxed) + 1;
    *app().preview.relock() = Some(preview);
    PREVIEW_HELD.store(number, Ordering::Relaxed);
    number
}

pub(crate) fn with_preview<T>(action: impl FnOnce(&Preview) -> T) -> Option<T> {
    let preview = app().preview.relock();
    preview.as_ref().map(action)
}

/// Starts the preview playing: what a film or video opened by its card's play button does
/// (`nr_opened_takes_play`).
#[no_mangle]
pub extern "C" fn nr_preview_play() {
    with_preview(|preview| preview.set_playing(true));
}

/// The window left full screen by a system route (the green button, ⌃⌘F, Mission Control), so
/// the picture stops filling the screen too.
#[no_mangle]
pub extern "C" fn nr_preview_leave_fullscreen() {
    with_preview(|preview| {
        preview.ask_fullscreen(crate::preview::player::video_controls::FullscreenAsk::Leave);
    });
}

#[no_mangle]
pub extern "C" fn nr_preview_resize(width: u32, height: u32) {
    with_preview(|preview| preview.resize(width, height));
}

#[no_mangle]
pub extern "C" fn nr_preview_info() -> NrPreviewInfo {
    let info = with_preview(Preview::info).unwrap_or_default();
    NrPreviewInfo {
        duration_seconds: info.duration_seconds,
        position_seconds: info.position_seconds,
        width: info.width,
        height: info.height,
        playing: info.playing,
        hdr: info.hdr,
        ready: info.ready,
        ended: info.ended,
        has_audio: info.has_audio,
        muted: info.muted,
        volume: info.volume,
        fullscreen: info.fullscreen,
        rate: info.rate,
        has_played: info.has_played,
        output_wanted: info.output_wanted(),
    }
}

/// Opens the video file at `path` in the preview, in place of whatever it held, paused on
/// its first frame. Nothing is drawn until `nr_preview_attach`. Returns the number its opener
/// closes it by (`nr_preview_close`).
///
/// # Safety
/// `path` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_preview_open(path: *const c_char) -> u64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let path = unsafe { text_of(path) };
    hold_preview(|| Preview::start_as(path, crate::preview::Playing::Video, 0.0))
}

/// Opens the sound file at `path` in the preview, in place of whatever it held, paused at its
/// start. It has no picture and takes no layer. Returns the number its opener closes it by
/// (`nr_preview_close`).
///
/// # Safety
/// `path` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_preview_open_sound(path: *const c_char) -> u64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let path = unsafe { text_of(path) };
    hold_preview(|| Preview::start_as(path, crate::preview::Playing::Sound, 0.0))
}

/// Fills `out` with the next `frames` frames of the preview's sound, interleaved in the output's
/// channels, 32-bit float at its rate (`nr_film_sound_output`), taken at the preview's clock;
/// silence when it is paused, muted or has no sound. The shell's audio output calls this from
/// its own thread.
///
/// # Safety
/// `out` must point to writable storage for `frames * channels` floats.
#[no_mangle]
pub unsafe extern "C" fn nr_preview_audio_render(out: *mut f32, frames: u32) {
    // SAFETY: the caller passes storage for one float per channel per frame.
    let out = unsafe {
        std::slice::from_raw_parts_mut(
            out,
            frames as usize * crate::preview::audio::OUTPUT.channels as usize,
        )
    };
    // Everyone who holds this lock holds it for a few instructions, so the output waits at
    // most that long; skipping a turn instead would be heard as a gap.
    if with_preview(|preview| preview.render_audio(out)).is_none() {
        out.fill(0.0);
    }
}

#[no_mangle]
pub extern "C" fn nr_preview_stop() {
    let preview = app().preview.relock().take();
    PREVIEW_HELD.store(0, std::sync::atomic::Ordering::Relaxed);
    if let Some(preview) = preview {
        preview.stop();
    }
}

/// Stops the preview if it still holds the file opened as `number` (`nr_preview_open`) and
/// returns whether it did. A file opened since is left playing, so a screen that goes away can
/// call this after the next screen has opened its own file.
#[no_mangle]
pub extern "C" fn nr_preview_close(number: u64) -> bool {
    let held = number != 0 && PREVIEW_HELD.load(std::sync::atomic::Ordering::Relaxed) == number;
    if held {
        nr_preview_stop();
    }
    held
}

/// Closes the file a page's player woke, when the preview still holds it.
fn close_page_preview() {
    nr_preview_close(PAGE_PREVIEW.swap(0, std::sync::atomic::Ordering::Relaxed));
}

/// The session of the terminal on screen as `number` (`nr_terminal_attach`).
pub(crate) fn with_shown<T>(number: u64, action: impl FnOnce(&Terminal) -> T) -> Option<T> {
    let app = app();
    let id = app.shown_terminals.relock().file(number)?.to_owned();
    let sessions = app.sessions.relock();
    sessions.get(&id).map(action)
}

/// The number of the terminal that has the keyboard, or was shown last; 0 for none.
pub(crate) fn front_terminal() -> u64 {
    app().shown_terminals.relock().front()
}

/// The terminal's text size in points: the shell measures its terminal font at this size
/// (`nr_terminal_cell`).
#[no_mangle]
pub extern "C" fn nr_terminal_font_points() -> f32 {
    crate::terminal::frame::FONT_POINTS
}

/// A terminal cell in whole pixels, with its baseline and line thickness.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NrTerminalCell {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub stroke: f32,
}

/// The cell for the terminal font as the shell measures it: its `ascent`, `descent` and a
/// character's `advance`, in pixels at `nr_terminal_font_points` and `scale` pixels per point.
#[no_mangle]
pub extern "C" fn nr_terminal_cell(
    ascent: f32,
    descent: f32,
    advance: f32,
    scale: f32,
) -> NrTerminalCell {
    let cell = crate::terminal::frame::CellMetrics::of_font(
        crate::terminal::frame::FontMetrics {
            ascent,
            descent,
            advance,
        },
        scale,
    );
    NrTerminalCell {
        width: cell.width,
        height: cell.height,
        baseline: cell.baseline,
        stroke: cell.stroke,
    }
}

/// The view a terminal is drawn in: `width` × `height` pixels, and its cell
/// (`nr_terminal_cell`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NrTerminalView {
    pub width: u32,
    pub height: u32,
    pub cell: NrTerminalCell,
}

impl NrTerminalView {
    fn size(self) -> crate::terminal::ViewSize {
        crate::terminal::ViewSize {
            width: self.width.max(1),
            height: self.height.max(1),
            cell: crate::terminal::frame::CellMetrics {
                width: self.cell.width.max(1.0),
                height: self.cell.height.max(1.0),
                baseline: self.cell.baseline,
                stroke: self.cell.stroke,
            },
        }
    }
}

/// Shows the session of the terminal file that is open in `view`, starting its shell when none
/// runs, and returns the number the terminal is known by on screen: every other
/// `nr_terminal_*` call names it, and `nr_terminal_detach` takes it off. 0 when no terminal
/// file is open. The shell draws its frames (`nr_terminal_frame`).
#[no_mangle]
pub extern "C" fn nr_terminal_attach(view: NrTerminalView) -> u64 {
    let Some(session) = opened_session() else {
        return 0;
    };
    show_session(&session, view.size())
}

/// As `nr_terminal_attach`, for the open session `id` wherever it runs: one of the sessions
/// tiled across the window. 0 when no such session is open.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_attach_file(id: *const c_char, view: NrTerminalView) -> u64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    let Some(session) = with_columns(|columns| columns.session(&id).cloned()).flatten() else {
        return 0;
    };
    show_session(&session, view.size())
}

/// The terminal colours of the theme in effect: its ground, text and accent surface, the
/// colour of a session that needs the person to mark what a find matched, and its sixteen.
fn terminal_palette() -> Palette {
    Palette::from_theme(&app().theme.relock())
}

/// Shows `session` in `view`, starting its shell in its folder when none runs, and returns the
/// number it is known by on screen.
fn show_session(session: &Session, view: crate::terminal::ViewSize) -> u64 {
    let id = session.id.as_str();
    let app = app();
    if let Some(far) = &session.far {
        crate::remote::app::see(far);
    }
    // Already running: show it as it was left.
    let running = {
        let sessions = app.sessions.relock();
        sessions.get(id).map(|session| session.attach(view))
    };
    if running.is_none() {
        let started = start_session(session, view);
        app.sessions.relock().insert(id.to_owned(), started);
        // The sessions list gains its row.
        crate::notify_changed();
    }
    fit_unfitted(view);
    app.shown_terminals.relock().show(id)
}

/// Fits every session started off screen and never shown to `view`, the size of a view here,
/// so each tab opens on a screen its program has already drawn at that size. A resize on
/// opening would have the program clear and redraw it in view.
fn fit_unfitted(view: crate::terminal::ViewSize) {
    for session in app().sessions.relock().values() {
        session.fit_unfitted(view);
    }
}

/// The terminal that shows the session on another computer that `session` names
/// (`launch::Elsewhere`). `None` for a session of this computer's own, and for a computer the
/// person has not paired with.
fn far_session(session: &Session, view: crate::terminal::ViewSize) -> Option<Terminal> {
    crate::remote::app::show(session.far.as_ref()?, view, terminal_palette())
}

/// The size a session starts at when no view shows it. The phone that asked for it fits it
/// next (`Terminal::hold_grid`), and a view here fits it when it opens.
const UNSHOWN_VIEW: crate::terminal::ViewSize = crate::terminal::ViewSize {
    width: 640,
    height: 384,
    cell: crate::terminal::frame::CellMetrics {
        width: 8.0,
        height: 16.0,
        baseline: 12.0,
        stroke: 1.0,
    },
};

/// Opens a session in `folder`, or at the top of the drive, and starts it with no view here
/// showing it, for a paired device: the person's shell, or `program` first. `folder` is by its
/// id, or by its path; one that is not there is the top. Returns its id, or `None` when no drive
/// is open.
pub(crate) fn start_unshown_for(folder: Option<&str>, program: Option<&str>) -> Option<String> {
    let opened = places::with_own(|columns| {
        let by_path = folder.filter(|folder| Path::new(folder).is_absolute());
        let location = match by_path {
            Some(path) => {
                let there = columns.workspace().location_at(Path::new(path));
                there.unwrap_or(crate::workspace::Location::ROOT)
            }
            None => crate::workspace::Location {
                folder_id: folder.map(str::to_owned),
            },
        };
        let id = columns.start_unshown_terminal(&location, interface_language())?;
        Ok::<_, crate::workspace::DriveError>(columns.session(&id).cloned())
    })?;
    let session = match opened {
        Ok(session) => session?,
        Err(error) => {
            eprintln!("a phone's session was not opened: {error}");
            return None;
        }
    };
    if let Some(program) = program {
        run_at_start(&session.id, program);
    }
    start_unshown(&session);
    // The sessions lists gained a row off the shell's thread.
    crate::notify_changed();
    Some(session.id)
}

/// Starts `session` with no view showing it, unless it already runs. A view fits it when one
/// opens (`show_session`).
fn start_unshown(session: &Session) {
    if app().sessions.relock().contains_key(&session.id) {
        return;
    }
    let started = start_session(session, UNSHOWN_VIEW);
    started.detach();
    started.mark_unfitted();
    app().sessions.relock().insert(session.id.clone(), started);
}

/// Starts every session that was open at the last quit, so each agent opens its conversation
/// again (`transcript::kept_resume`) without the person going to it first. Then what the bridge
/// kept that no session reads, and the agents' programs nothing runs, are taken out
/// (`sessions::bridge::tidy`).
pub(crate) fn start_kept_sessions() {
    let metadata =
        places::with_own(|columns| columns.workspace().metadata_directory().to_path_buf());
    let paths = crate::paths::get();
    let mut named = crate::sessions::bridge::resumed(&paths.support, metadata.as_deref());
    let kept = places::with_own(|columns| columns.sessions().to_vec()).unwrap_or_default();
    for session in &kept {
        start_unshown(session);
    }
    if !kept.is_empty() {
        crate::notify_changed();
    }
    named.extend(
        app()
            .sessions
            .relock()
            .values()
            .filter_map(Terminal::logged),
    );
    crate::sessions::bridge::tidy(paths.bridge(), named);
}

/// The `command` a session kept, with the bridge of the app that runs now
/// (`resume::with_bridge`).
fn by_the_bridge_there_now(command: String) -> String {
    match crate::sessions::bridge::program() {
        Some(bridge) => crate::terminal::resume::with_bridge(HOST_SHELL, &command, &bridge),
        None => command,
    }
}

/// Starts `session`, fitted to `view`: its shell, in its folder.
fn start_session(session: &Session, view: crate::terminal::ViewSize) -> Terminal {
    if let Some(far) = far_session(session, view) {
        return far;
    }
    let id = session.id.as_str();
    let environment: Vec<(String, String)> = std::env::vars().collect();
    let palette = terminal_palette();
    // Read before the sessions' lock, which the columns' lock never waits under.
    let metadata =
        places::with_own(|columns| columns.workspace().metadata_directory().to_path_buf());
    // The session has its folder; the person decides what runs (ADR-0005).
    let shell = choose_shell(std::env::var("SHELL").ok().as_deref());
    let directory = session.folder.clone();
    // Agents started in this session learn how to report activity. The hook files live in the
    // app's data; if writing them fails, the session runs unreported.
    let harness_home = crate::paths::get().support;
    let session = match crate::terminal::harness::write_harness_files(&harness_home) {
        Ok(plugin) => crate::terminal::harness::session_environment(&plugin),
        Err(error) => {
            eprintln!("the terminal's activity hooks were not written: {error}");
            Vec::new()
        }
    };
    // An agent open in it at the last quit opens its conversation again; a new session runs
    // what it was started for. The shell runs it before its first prompt, or, when it is not
    // one known to, has it typed once it waits at its prompt.
    let resume = metadata
        .as_deref()
        .and_then(|metadata| crate::terminal::transcript::kept_resume(metadata, id))
        .map(by_the_bridge_there_now);
    // A known agent asked for by its plain command, or with flags that only choose what its
    // conversation has options for, is run by the app's bridge (ADR-0021).
    let asked = app().run_at_start.relock().remove(id);
    let asked = asked.map(|command| crate::sessions::bridge::through(&command, &directory));
    let first = resume.or(asked).map(|command| command.trim().to_owned());
    let by_shell = runs_first(HOST_SHELL, &shell);
    let launch = build_launch(&directory, &environment, &shell, &session);
    // The keeper that holds the session's shell while the app is away (ADR-0017). One still
    // running holds the session as the last quit, update or crash left it: nothing is started.
    let keep = metadata.as_deref().and_then(|metadata| {
        crate::sessions::kept::keep_of(crate::paths::get().keepers.as_deref(), metadata, id)
    });
    let rejoined = keep
        .clone()
        .and_then(|keep| Terminal::rejoin(view, launch.clone(), keep, palette));
    if let Some(rejoined) = rejoined {
        // Its agent is still in the conversation it was in at the quit, and says so only at
        // its next turn: known from now, another session that resumes it is shown this one.
        let resumed = first.as_deref();
        if let Some(conversation) = resumed.and_then(crate::terminal::resume::conversation_of) {
            rejoined.was_in(conversation);
        }
        return rejoined;
    }
    let launch = match &first {
        Some(command) if by_shell => launch.running_first(HOST_SHELL, command),
        Some(_) | None => launch,
    };
    // The terminal's output from before the last quit shows above the new shell.
    let restored = metadata
        .as_deref()
        .and_then(|metadata| crate::terminal::transcript::kept(metadata, id))
        .map(|text| crate::terminal::transcript::shown(&text, interface_language()))
        .unwrap_or_default();
    let started = Terminal::start_under(view, launch, keep, palette, &restored);
    if let Some(command) = first.filter(|_| !by_shell) {
        started.type_ahead(format!("{command}\r").into_bytes());
    }
    started
}

/// The command of the agent the person started last (`resume::again`): the one started since
/// the app started, which is then kept in the app's folder, else the one kept there before.
pub fn agent_started_last() -> Option<String> {
    let support = crate::paths::get().support;
    let Some(command) = crate::terminal::resume::started_last() else {
        return crate::terminal::resume::kept_again(&support);
    };
    if let Err(error) = crate::terminal::resume::keep_again(&support, &command) {
        eprintln!("terminal\tthe last agent's command was not kept: {error}");
    }
    Some(command)
}

/// Has the session `id` run `command` when it first starts (`start_session`): one line, as the
/// person would type it at their prompt.
pub fn run_at_start(id: &str, command: &str) {
    app()
        .run_at_start
        .relock()
        .insert(id.to_owned(), command.to_owned());
}

/// Takes the terminal shown as `number` off screen. Its session runs on, and is marked off
/// screen unless another screen shows it now (the next tab's, which took it over).
#[no_mangle]
pub extern "C" fn nr_terminal_detach(number: u64) {
    let app = app();
    let gone = app.shown_terminals.relock().hide(number);
    if let Some(id) = gone {
        let sessions = app.sessions.relock();
        if let Some(session) = sessions.get(&id) {
            session.detach();
        }
    }
}

/// The session the window shows, when it shows one.
fn opened_session() -> Option<Session> {
    let columns = app().columns.relock();
    let columns = columns.as_ref()?;
    let opened = columns.opened()?;
    columns.session(&opened.id).cloned()
}

/// The id of the open session that runs in `terminal`.
pub(crate) fn session_in(terminal: &Terminal) -> Option<String> {
    let sessions = app().sessions.relock();
    let mut open = sessions.iter();
    open.find(|(_, open)| open.is(terminal))
        .map(|(id, _)| id.clone())
}

/// What a file of the drive is.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrFileKind {
    Folder,
    Timeline,
    Page,
    Terminal,
    Image,
    Video,
    Audio,
    /// Any other file.
    File,
}

/// One row of the tree. `holds_files` is true for a folder: the tree opens it in place. For a terminal, `terminal::activity`
/// is 0 not running, 1 idle, 2 starting, 3 working, 4 needs you, 5 finished, 6 ended.
///
/// `id` names the file in every command that takes ids.
#[repr(C)]
pub struct NrFileRow {
    pub title: NrText,
    pub kind: NrFileKind,
    pub holds_files: bool,
    pub terminal_activity: u32,
    pub id: NrText,
    /// A file of source code, which is marked with the code glyph.
    pub code: bool,
    /// What files dragged within the drive can be dropped on: a folder, to move into it, or a
    /// terminal whose program reads them (`takes_references`).
    pub takes_drops: bool,
    /// A terminal whose program is running and reads what is pasted: files dropped on it are
    /// handed to it as references (`reference_files`).
    pub takes_references: bool,
    /// The name, among the app's pictures, of the mark of the agent started in a terminal;
    /// empty for a terminal with none, which shows the terminal glyph, and for anything else.
    pub terminal_logo: NrText,
    pub use_icon: bool,
    /// The glyph shown where no picture of the file is drawn, by its name (`glyph::Glyph`).
    pub glyph: NrText,
}

/// One file as a shell's row. The text borrows from `entry`.
pub(crate) fn file_row(entry: &crate::workspace::Entry, running: &[RunningSession]) -> NrFileRow {
    file_row_with(
        entry,
        running.iter().find(|session| session.id == entry.id),
        None,
    )
}

/// One row of a file, as `file_row` makes it, with `session` the one running in it, if any.
pub(crate) fn file_row_with(
    entry: &crate::workspace::Entry,
    session: Option<&RunningSession>,
    icon: Option<crate::glyph::Glyph>,
) -> NrFileRow {
    let activity = session.map_or(0, |session| session.activity);
    let takes_references = entry.kind == EntryKind::Terminal
        && crate::terminal::activity::Activity::numbered(activity)
            .is_some_and(crate::terminal::activity::Activity::takes_references);
    NrFileRow {
        title: NrText::borrowing(&entry.title),
        kind: file_kind(entry.kind),
        holds_files: entry.kind.holds_files(),
        terminal_activity: activity,
        id: NrText::borrowing(&entry.id),
        code: entry.family == crate::workspace::FileFamily::Code,
        takes_drops: entry.kind == EntryKind::Folder || takes_references,
        takes_references,
        terminal_logo: NrText::borrowing(session.map_or("", RunningSession::logo)),
        use_icon: icon.is_some(),
        glyph: NrText::borrowing(
            icon.unwrap_or_else(|| crate::list::file_glyph(entry.kind, entry.family))
                .name(),
        ),
    }
}

/// A session running: its terminal file's id, its activity as a row's number, and the agent
/// the person has started in it.
pub(crate) struct RunningSession {
    pub id: String,
    pub activity: u32,
    pub agent: Option<crate::terminal::agent::Agent>,
    /// What its agent left running in the background (`terminal::activity::Session::jobs`).
    pub jobs: Vec<String>,
}

impl RunningSession {
    /// The name of its agent's mark among the app's pictures; empty with no agent, or one
    /// whose mark is not shown.
    pub fn logo(&self) -> &'static str {
        self.agent
            .and_then(crate::terminal::agent::Agent::logo)
            .unwrap_or("")
    }
}

/// Every session running.
pub(crate) fn running_sessions() -> Vec<RunningSession> {
    app()
        .sessions
        .relock()
        .iter()
        .map(|(id, session)| RunningSession {
            id: id.clone(),
            activity: session.activity().number(),
            agent: session.agent(),
            jobs: session.jobs(),
        })
        .collect()
}

/// The session running in the terminal file `id`, if any. It takes one look under the lock and
/// copies nothing when none runs, because rows call it every frame.
pub(crate) fn running_session(id: &str) -> Option<RunningSession> {
    if let Some(far) = Elsewhere::of(id) {
        return crate::remote::app::session(&far).map(|far| RunningSession {
            id: id.to_owned(),
            activity: far.doing_what().number(),
            agent: far.agent(),
            jobs: Vec::new(),
        });
    }
    app()
        .sessions
        .relock()
        .get(id)
        .map(|session| RunningSession {
            id: id.to_owned(),
            activity: session.activity().number(),
            agent: session.agent(),
            jobs: session.jobs(),
        })
}

/// How a terminal doing a row's `terminal::activity` looks (`terminal::activity::look`), as theme
/// colour names: the corner dot (empty for none) at its own opacity times `dot_fade`, and the
/// word under a card's name.
#[repr(C)]
pub struct NrTerminalLook {
    pub dot: NrText,
    pub dot_fade: f64,
    /// The shape the dot takes (`terminal::activity::Sign::name`).
    pub sign: NrText,
    pub label: NrText,
}

#[no_mangle]
pub extern "C" fn nr_terminal_look(activity: u32) -> NrTerminalLook {
    let look =
        crate::terminal::activity::look(crate::terminal::activity::Activity::numbered(activity));
    NrTerminalLook {
        dot: NrText::borrowing(look.dot.map_or("", Token::name)),
        dot_fade: look.dot_fade,
        sign: NrText::borrowing(look.sign.name()),
        label: NrText::borrowing(look.label.name()),
    }
}

/// Lends a text the core just made, valid until the next call that lends one.
pub(crate) fn lend(text: String) -> NrText {
    static LENT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    NrText::lend_into(&LENT, text)
}

/// Ids as a shell passes several: one per line.
pub(crate) fn ids_of(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The file shown beside the sidebar. `kind` as in `NrFileRow`.
#[repr(C)]
pub struct NrOpened {
    pub title: NrText,
    pub kind: NrFileKind,
}

/// A colour as gamma-encoded sRGB with straight alpha, each 0–1.
#[repr(C)]
pub struct NrColor {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

pub(crate) fn file_kind(kind: EntryKind) -> NrFileKind {
    match kind {
        EntryKind::Folder => NrFileKind::Folder,
        EntryKind::Page => NrFileKind::Page,
        EntryKind::Terminal => NrFileKind::Terminal,
        EntryKind::Image => NrFileKind::Image,
        EntryKind::Video => NrFileKind::Video,
        EntryKind::Audio => NrFileKind::Audio,
        EntryKind::File | EntryKind::Web => NrFileKind::File,
    }
}

/// A string the shell passed, copied; a null pointer reads as an empty string.
///
/// # Safety
/// `text` is null or a NUL-terminated string.
pub(crate) unsafe fn text_of(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the caller passes a NUL-terminated string.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn with_columns<T>(action: impl FnOnce(&mut Columns) -> T) -> Option<T> {
    let mut columns = crate::started()?.columns.relock();
    columns.as_mut().map(action)
}

/// Goes up whenever the tree, a tab or the open file changes. A shell redraws when it differs from
/// the value it last drew.
#[no_mangle]
pub extern "C" fn nr_columns_revision() -> u64 {
    let redraws = *app().redraws.relock();
    with_columns(|columns| columns.revision()).unwrap_or(0) + redraws
}

/// The interface language code. English only (ADR-0001), because a partly translated catalog
/// shows mostly English with bits of the person's own language mixed in. Adding a language
/// means adding its catalog (`strings/<code>.json`, `build.rs`) and choosing it here from the
/// system's preferred languages or Settings. Dates and money follow the person's region
/// regardless (`format`).
pub(crate) const fn interface_language() -> &'static str {
    crate::strings::LANGUAGES[0]
}

/// Opens the diagnostic log in the app's logs folder (`paths::Paths::logs`) and writes its two
/// opening lines (`diagnostics::start`), which say where it is and what is running, using facts
/// only the platform knows (`startup`). If the folder cannot be used, the app runs without a log
/// and says so on the error output.
pub fn log_start(startup: &crate::diagnostics::Startup) {
    let paths = crate::paths::get();
    crate::diagnostics::start(&paths.logs, &paths.support, startup);
}

/// The folder the diagnostic log is in, which Help → Open Diagnostic Logs opens. Empty when
/// the app has no log.
#[no_mangle]
pub extern "C" fn nr_log_directory() -> NrText {
    lend(
        crate::diagnostics::directory().map_or_else(String::new, |directory| {
            directory.to_string_lossy().into_owned()
        }),
    )
}

/// Settings' page while the active tab is the Settings tab (`settings::page::shown`), or -1 in any
/// other tab.
#[no_mangle]
pub extern "C" fn nr_settings_tab() -> i32 {
    if with_columns(|columns| columns.active_settings()).unwrap_or(false) {
        crate::settings::page::shown() as i32
    } else {
        -1
    }
}

/// Opens Settings in a tab of their own beside the active one, or selects that tab when it is
/// already open. They close as any tab does. Without a drive there are no tabs, so nothing
/// opens.
#[no_mangle]
pub extern "C" fn nr_settings_open() {
    with_columns(|columns| columns.open_settings_tab());
}

/// The path of the open file, or an empty text when none is open.
#[no_mangle]
pub extern "C" fn nr_opened_path() -> NrText {
    lend(
        with_columns(|columns| {
            let id = columns.opened()?.id.clone();
            columns.workspace().path_of(&id).ok()
        })
        .flatten()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default(),
    )
}

/// Keeps the watched folders in step with the folders the tree lists and the live HTML pages. In
/// another computer's drive they, and the open files, are what that computer keeps in step here.
pub(crate) fn watch_open_columns() {
    let looked = with_columns(|columns| {
        let key = columns.computer().map(str::to_owned);
        (columns.directories(), key, columns.open_files())
    });
    let Some((mut folders, key, files)) = looked else {
        return;
    };
    for folder in crate::page::watch::folders() {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    if let Some(key) = key {
        // A page shows pictures beside it, whether the tree lists its folder or not.
        let beside = files
            .iter()
            .filter_map(|file| Some(file.parent()?.to_owned()));
        let looked = folders.iter().cloned().chain(beside).collect();
        crate::remote::app::view(&key, looked, files);
    }
    // Whatever the person did to the tabs comes by here.
    with_columns(|columns| columns.tabs_changed());
    if let Some(watch) = app().watcher.relock().as_mut() {
        let unwatched = watch.watch(&folders);
        UNWATCHED.store(
            needs_looking_at(&unwatched),
            std::sync::atomic::Ordering::SeqCst,
        );
        watch.watch_held(&crate::page::watch::logs());
    }
}

/// A listed folder may have changed since the tree was last listed.
static FOLDERS_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn folders_changed() {
    FOLDERS_CHANGED.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// A listed folder is not watched, so nothing tells of what changes in it: none is until the
/// watcher starts, and where a Linux computer has no watches left it can't start, or can't take
/// one more folder.
static UNWATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether what changes in one of `unwatched` would be told by nobody. One that is not there has
/// nothing to change: counted, a page that asks for a folder nobody made would have the tree
/// listed with every news.
fn needs_looking_at(unwatched: &std::collections::BTreeSet<PathBuf>) -> bool {
    unwatched.iter().any(|folder| folder.is_dir())
}

/// Lists the tree again (`nr_columns_refresh`) if a listed folder may have changed since it last
/// was, or one is not watched. The shell asks each time the core woke it.
pub fn columns_follow_disk() {
    use std::sync::atomic::Ordering::SeqCst;
    if FOLDERS_CHANGED.swap(false, SeqCst) || UNWATCHED.load(SeqCst) {
        nr_columns_refresh();
    }
}

/// Has the window look at the disk as after a change, which also syncs what is watched
/// (`watch_open_columns`). Any thread may call it.
pub(crate) fn look_at_disk() {
    folders_changed();
    let changed = *app().changed.relock();
    if let Some(changed) = changed {
        changed();
    }
}

/// Asks to be told when a folder the tree lists changes on disk, or the core has other news.
/// `changed` is called on a thread of the core's own; the shell hops to its UI thread and calls
/// `columns_follow_disk`.
#[no_mangle]
pub extern "C" fn nr_columns_watch(changed: extern "C" fn()) {
    *app().changed.relock() = Some(changed);
    let told = move || {
        folders_changed();
        changed();
    };
    match crate::drive::watch::FolderWatch::resting(told, rest_after_listing) {
        Ok(watch) => {
            *app().watcher.relock() = Some(watch);
            watch_open_columns();
        }
        Err(error) => eprintln!("the drive is not being watched: {error}"),
    }
}

/// A shell's reader of the platform's file index. It writes what the index knows about the
/// file at the NUL-terminated `path` into `out` (at most `capacity` bytes of UTF-8), one
/// `key<TAB>value` per line, and returns how many bytes it wrote. The keys are `added` and
/// `opened` (seconds since 1970), `width`, `height`, `duration` (seconds), `camera`,
/// `author`, `comment` and `source`; `author` and `source` may repeat.
/// Calling requires a live NUL-terminated path and an output buffer of `capacity` bytes.
pub type NrFileIndex =
    unsafe extern "C" fn(path: *const c_char, out: *mut u8, capacity: usize) -> usize;

/// Moves `path` to the system trash. Returns -1 when refused, else how many UTF-8 bytes of the
/// item's new path it wrote into `landed` (0 when the platform cannot say).
pub type NrTrash = extern "C" fn(path: *const c_char, landed: *mut u8, capacity: usize) -> i64;

/// Room for the trash to report where it put a file: Windows' longest path, 32,767 UTF-16
/// units, at up to 3 UTF-8 bytes each.
const TRASH_LANDED_CAPACITY: usize = 3 * 32_767;

/// The platform's file readers and trash, passed with the drive to `nr_drive_start` so the
/// first listing already has what the readers say and no folder is listed again because a
/// reader came late. A piece the platform lacks is `None`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NrFileSystem {
    /// The platform's file index. Without it the details that come from the index stay
    /// unknown.
    pub file_index: Option<NrFileIndex>,
    /// The platform's name for a file's kind ("PNG image"), as Finder's Kind column says it,
    /// written as `NrFileIndex` writes its lines, or nothing when the platform has none.
    /// Without it the kinds are the drive's own words.
    pub describe_kind: Option<NrFileIndex>,
    /// The system's trash. Without it nothing can be deleted.
    pub trash: Option<NrTrash>,
}

impl NrFileSystem {
    /// Nothing at all: what a drive has before `nr_drive_start`.
    pub const NONE: Self = Self {
        file_index: None,
        describe_kind: None,
        trash: None,
    };
}

/// Gives `workspace` the platform's readers and its trash (for a check, the check's own trash),
/// as far as the shell has provided them.
fn equip(workspace: &mut Workspace) {
    let readers = *app().files.relock();
    if let Some(describe) = readers.describe_kind {
        workspace.set_kind_describer(platform_words(describe));
    }
    if let Some(index) = readers.file_index {
        workspace.set_file_index(platform_file_index(index));
    }
    if let Some(trash) = run_trash(readers.trash) {
        workspace.set_trash(trash);
    }
}

/// What the platform says of a file in a few words, as `describe` writes them: its kind's name
/// or its default app's.
fn platform_words(describe: NrFileIndex) -> crate::workspace::FileWords {
    Box::new(move |path| {
        let text = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
        let mut buffer = vec![0u8; 512];
        // SAFETY: the path and writable buffer remain live for this call.
        let written =
            unsafe { describe(text.as_ptr(), buffer.as_mut_ptr(), buffer.len()) }.min(buffer.len());
        (written > 0).then(|| String::from_utf8_lossy(&buffer[..written]).into_owned())
    })
}

/// What the platform's file index knows about a file, as `index` writes it.
fn platform_file_index(index: NrFileIndex) -> crate::workspace::FileIndex {
    Box::new(move |path| {
        let text = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
        let mut buffer = vec![0u8; 16 * 1024];
        // SAFETY: the path and writable buffer remain live for this call.
        let written =
            unsafe { index(text.as_ptr(), buffer.as_mut_ptr(), buffer.len()) }.min(buffer.len());
        (written > 0)
            .then(|| crate::workspace::Indexed::parse(&String::from_utf8_lossy(&buffer[..written])))
    })
}

/// The trash this run deletes into: a check's own folder, none for any other check, else the
/// system's trash `system` when the shell gave one.
fn run_trash(system: Option<NrTrash>) -> Option<crate::workspace::Trash> {
    // A check names a folder of its own to stand for the trash (`NR_TRASH`): nothing it
    // deletes reaches the system's.
    if let Some(folder) = std::env::var_os("NR_TRASH").filter(|folder| !folder.is_empty()) {
        return Some(crate::workspace::trash_into(PathBuf::from(folder)));
    }
    // Any other check reaches no trash at all: nothing it deletes goes anywhere.
    if crate::launch::get().unattended {
        return None;
    }
    system.map(system_trash)
}

/// Puts what is at `path`, which is in no drive, in the trash this run deletes into. Whether it is
/// there now.
pub(crate) fn to_trash(path: &Path) -> bool {
    let trash = run_trash(app().files.relock().trash);
    trash.is_some_and(|trash| match trash(path) {
        Ok(_) => true,
        Err(refused) => {
            eprintln!("{} did not go to the trash: {refused}", path.display());
            false
        }
    })
}

/// The system's trash, moved into through `trash`, which says where it put the file when the
/// platform can.
fn system_trash(trash: NrTrash) -> crate::workspace::Trash {
    Box::new(move |path| {
        let text = std::ffi::CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| std::io::Error::other("the path holds a NUL"))?;
        let mut landed = vec![0u8; TRASH_LANDED_CAPACITY];
        let written = trash(text.as_ptr(), landed.as_mut_ptr(), landed.len());
        let Ok(written) = usize::try_from(written) else {
            return Err(std::io::Error::other("the system refused"));
        };
        // A platform that cannot say, or says more than it was given room for, leaves it unknown.
        Ok((1..=landed.len())
            .contains(&written)
            .then(|| PathBuf::from(String::from_utf8_lossy(&landed[..written]).into_owned())))
    })
}

/// Opens the drive at `directory`, with what the app keeps for it in `metadata`, given the
/// platform's readers before its first folder is listed.
fn open_drive(directory: &Path, metadata: &Path) -> crate::workspace::DriveResult<Columns> {
    let mut workspace = Workspace::open(directory, metadata)?;
    equip(&mut workspace);
    workspace.load_icons(&crate::paths::get().settings_file);
    Columns::open(workspace)
}

/// The drive of the computer with `key`, as it is kept here (`remote::reach`). `None` when that
/// computer is not paired with, or shows none.
pub(crate) fn open_drive_there(key: &str) -> Option<Columns> {
    let (folder, name) = crate::remote::app::drive(key)?;
    let support = crate::paths::get().support;
    let metadata = crate::drive::selection::metadata_directory(&support, &folder);
    let opened = Workspace::open(&folder, &metadata).and_then(|mut workspace| {
        equip(&mut workspace);
        // What is deleted goes to that computer's trash, and what is moved is moved there.
        workspace.set_trash(Box::new(crate::remote::app::trash_there));
        workspace.set_moved(Box::new(crate::remote::app::move_there));
        workspace.set_copies(Box::new(crate::remote::app::copy_there));
        workspace.set_root_label(name);
        // Its icons are chosen on that computer, and not this person's settings here.
        workspace.load_icons(&metadata.join(crate::settings::file::NAME));
        Columns::open(workspace)
    });
    match opened {
        Ok(mut columns) => {
            columns.is_of(key);
            Some(columns)
        }
        Err(error) => {
            eprintln!("a computer's drive did not open: {error}");
            None
        }
    }
}

/// The window shows another drive than before (`places::show`): the page of the one before is let
/// go, and the tree is listed and watched.
pub(crate) fn another_drive_shows() {
    *app().page.relock() = None;
    *app().page_file.relock() = None;
    // Its revision could equal the one's before.
    *app().redraws.relock() += 1_000_000;
    nr_columns_refresh();
    crate::notify_changed();
}

/// Opens the drive at `directory`, keeping what the app keeps for it under `support`.
fn open_selected(support: &Path, directory: &Path) -> bool {
    let metadata = crate::drive::selection::metadata_directory(support, directory);
    match open_drive(directory, &metadata) {
        Ok(columns) => {
            *app().columns.relock() = Some(columns);
            *app().support.relock() = Some((support.to_path_buf(), directory.to_path_buf()));
            watch_open_columns();
            // The sessions open at the last quit come back.
            start_kept_sessions();
            crate::sessions::ffi::find_installed_agents();
            open_waiting_arrivals();
            true
        }
        Err(error) => {
            eprintln!("the drive did not open: {error}");
            false
        }
    }
}

/// How the drive opened at launch.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrDriveStart {
    /// No drive has been chosen.
    Unchosen,
    Open,
    /// The chosen drive cannot be opened.
    Unavailable,
    /// A check's folder could not be opened, which ends the app (the reason is logged and said
    /// on the error output).
    CheckFailed,
}

/// Opens the drive at launch: a check's own (`NR_WORKSPACE`), else the folder chosen on this
/// computer. `files` is what the platform reads of each file and its
/// trash; the drive has them from its first listing on, and so does a drive chosen later.
#[no_mangle]
pub extern "C" fn nr_drive_start(files: NrFileSystem) -> NrDriveStart {
    // A host with no window that serves this computer's sessions gives way to the app
    // (ADR-0019), before the sessions it leaves are joined.
    crate::remote::host::app_takes_over();
    *app().files.relock() = files;
    let paths = crate::paths::get();
    if paths.fixed_drive.is_none() {
        return open_chosen(&paths.support);
    }
    open_fixed(&paths)
}

/// Opens the drive a check names (`NR_WORKSPACE`).
fn open_fixed(paths: &crate::paths::Paths) -> NrDriveStart {
    let Some(folder) = &paths.fixed_drive else {
        return NrDriveStart::Unchosen;
    };
    match open_drive(folder, &paths.check_metadata) {
        Ok(columns) => {
            *app().columns.relock() = Some(columns);
            start_kept_sessions();
            crate::sessions::ffi::find_installed_agents();
            open_waiting_arrivals();
            NrDriveStart::Open
        }
        Err(error) => {
            eprintln!("the drive did not open: {error}");
            let folder = folder.to_string_lossy();
            crate::diagnostics::write_with(
                crate::diagnostics::Level::Error,
                "the drive folder could not be opened",
                &serde_json::json!({ "folder": folder }),
            );
            eprintln!("the drive folder could not be opened");
            NrDriveStart::CheckFailed
        }
    }
}

/// Opens the drive for the host with no window (`remote::host`): a check's own, else `named`,
/// else the folder chosen on this computer, else the person's home folder. A folder named, or
/// the home folder taken for want of a choice, is the choice kept from then on. Why not, in
/// words, when none opens.
pub(crate) fn open_drive_for_host(named: Option<&Path>) -> Result<(), String> {
    open_named_for_host(named)?;
    // There is no shell whose trash it could be (`NrFileSystem`).
    if crate::remote::host::serves_the_person_s_own_folder() {
        let trash = Box::new(crate::drive::trash::trash);
        with_columns(|columns| columns.workspace().set_trash(trash));
    }
    Ok(())
}

fn open_named_for_host(named: Option<&Path>) -> Result<(), String> {
    use crate::drive::selection::Selection;
    let paths = crate::paths::get();
    if paths.fixed_drive.is_some() {
        return match open_fixed(&paths) {
            NrDriveStart::Open => Ok(()),
            _ => Err("the check's folder could not be opened".to_owned()),
        };
    }
    let folder = match (named, crate::drive::selection::read(&paths.settings_file)) {
        (Some(named), _) => named.to_path_buf(),
        (None, Selection::Ready(chosen)) => chosen,
        (None, Selection::Unavailable(chosen)) => {
            return Err(format!("{} is not there", chosen.display()));
        }
        (None, Selection::Unconfigured) => {
            crate::paths::home().ok_or("no folder was named and there is no home folder")?
        }
    };
    let chosen =
        crate::drive::selection::choose(&paths.settings_file, &folder, interface_language())?;
    if open_selected(&paths.support, &chosen) {
        Ok(())
    } else {
        Err(format!("{} could not be opened", chosen.display()))
    }
}

/// Opens the folder chosen on this device, as the settings file keeps it.
fn open_chosen(support: &Path) -> NrDriveStart {
    use crate::drive::selection::Selection;
    match crate::drive::selection::read(&crate::paths::get().settings_file) {
        Selection::Unconfigured => NrDriveStart::Unchosen,
        Selection::Ready(directory) if open_selected(support, &directory) => NrDriveStart::Open,
        Selection::Ready(_) | Selection::Unavailable(_) => NrDriveStart::Unavailable,
    }
}

/// Makes the folder at `directory` the drive and opens it; every running terminal ends,
/// since each ran in the drive that is closing. Returns why not, or an empty text.
///
/// # Safety
/// Both arguments must point to NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_selection_choose(
    support: *const c_char,
    directory: *const c_char,
) -> NrText {
    // SAFETY: the caller passes NUL-terminated strings.
    let (support, directory) = unsafe {
        (
            PathBuf::from(text_of(support)),
            PathBuf::from(text_of(directory)),
        )
    };
    let chosen = match crate::drive::selection::choose(
        &crate::paths::get().settings_file,
        &directory,
        interface_language(),
    ) {
        Ok(chosen) => chosen,
        Err(refusal) => return lend(refusal),
    };
    nr_terminals_quit();
    *app().page.relock() = None;
    *app().page_file.relock() = None;
    if open_selected(&support, &chosen) {
        // The window redraws: a new drive's revision could equal the old one's.
        *app().redraws.relock() += 1_000_000;
        lend(String::new())
    } else {
        lend(
            crate::strings::text(
                interface_language(),
                crate::strings::key::ONBOARDING_CHOOSE_REFUSED,
            )
            .to_owned(),
        )
    }
}

/// What was asked for before the drive opened, as when the request launched the app, the first
/// asked for first. A theme waits only for the settings (`nr_appearance_start`).
static WAITING: std::sync::Mutex<Vec<Arrival>> = std::sync::Mutex::new(Vec::new());

/// The window's coming forward and what was opened while it was away, which decide whether what
/// another program opens shows at once (`Arrivals`).
static ARRIVALS: std::sync::Mutex<Arrivals> = std::sync::Mutex::new(Arrivals::new());

/// The file last handed to its own application (`nr_take_opened_elsewhere`).
static HANDED_ON: std::sync::Mutex<HandedOn> = std::sync::Mutex::new(HandedOn::new());

/// Opens `path` in the drive in its own tab, as `Columns::open_from_outside` does: what another
/// program or an agent asks the app to open (`open -a Northroom <path>` on a Mac,
/// `northroom <path>` elsewhere). It shows at once when the open brought the window forward,
/// and otherwise waits beside the tab in use, marked (`Arrivals`). Before the drive is open the
/// path waits for it, and a theme for the settings, which say where themes are kept: a Mac names
/// the file that launched the app before the app starts. Returns why not, or an empty text, as
/// for a theme, which takes a while and says for itself when it is refused (`app_ffi::open_skin`);
/// the window draws again either way.
///
/// # Safety
/// `path` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_open_path(path: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let path = PathBuf::from(unsafe { text_of(path) });
    // A skin sent to the person is put on, not opened as a folder (ADR-0027).
    let settings_are_read = with_appearance(|settings| settings.skins_folder().is_some());
    if settings_are_read && crate::app_ffi::open_skin(&path) {
        return lend(String::new());
    }
    let now = std::time::Instant::now();
    if HANDED_ON
        .relock()
        .came_back(&crate::paths::plain(&path), now)
    {
        crate::app_ffi::nothing_opened(&path);
        return lend(String::new());
    }
    let arrival = Arrival::File(path);
    if app().columns.relock().is_none() {
        WAITING.relock().push(arrival);
        return lend(String::new());
    }
    let opening = ARRIVALS.relock().opening(&arrival, now);
    let refusal = open_arrival(&arrival, opening);
    crate::notify_changed();
    refusal
}

/// Opens the web address `address` another program handed the app in a web tab: a link pressed in
/// Mail while Northroom is the default browser, or `open https://…` in a script. It shows at once
/// or waits, and waits for the drive, as a file does (`nr_open_path`). False for what is no web
/// address, and where there are no web tabs (`web::TABS`).
pub fn open_address_here(address: &str) -> bool {
    if crate::web::follow(address, true, false) != crate::web::Follow::Tab {
        return false;
    }
    let arrival = Arrival::Page(address.to_owned());
    if app().columns.relock().is_none() {
        WAITING.relock().push(arrival);
        return true;
    }
    let opening = ARRIVALS
        .relock()
        .opening(&arrival, std::time::Instant::now());
    let _ = open_arrival(&arrival, opening);
    crate::notify_changed();
    true
}

/// Opens `arrival` in its own tab. Returns why not, or an empty text.
fn open_arrival(arrival: &Arrival, opening: Opening) -> NrText {
    match arrival {
        Arrival::File(path) => refusal_of(places::open_here(path, opening)),
        Arrival::Page(address) => {
            with_columns(|columns| columns.open_web_from_outside(address, opening));
            refusal_of(Ok(()))
        }
    }
}

/// The window came forward: the person is in it from now on. What another program opened just
/// before, which is what brought it forward, shows now.
#[no_mangle]
pub extern "C" fn nr_window_came_forward() {
    look_at_the_day();
    if crate::skin::library::is_open() && with_appearance(|settings| settings.has_received()) {
        crate::skin::library::look();
    }
    match ARRIVALS.relock().came_forward(std::time::Instant::now()) {
        // Its tab, which waits, is found by its path.
        Some(Arrival::File(path)) => {
            let _ = refusal_of(places::open_here(&path, Opening::Front));
        }
        Some(Arrival::Page(address)) => {
            with_columns(|columns| columns.show_waiting_page(&address));
            watch_open_columns();
        }
        None => {}
    }
}

/// The window went back: another app, or none, is in use.
#[no_mangle]
pub extern "C" fn nr_window_went_back() {
    ARRIVALS.relock().went_back();
}

/// Puts on the themes that waited for the settings, now that they are read. Anything else waits
/// on for the drive.
fn open_waiting_themes() {
    let waiting = std::mem::take(&mut *WAITING.relock());
    let others = waiting.into_iter().filter(|arrival| match arrival {
        Arrival::File(path) => !crate::app_ffi::open_skin(path),
        Arrival::Page(_) => true,
    });
    let others: Vec<Arrival> = others.collect();
    WAITING.relock().extend(others);
}

/// Opens what waited for the drive, now that it is open: in front, since nothing was being said
/// before there was a window to say it in. The last asked for stays there.
fn open_waiting_arrivals() {
    for arrival in std::mem::take(&mut *WAITING.relock()) {
        let _ = open_arrival(&arrival, Opening::Front);
    }
}

/// Runs a file operation and reports a refusal. Returns the refusal's words, or an empty text
/// when it went through; valid until the next file operation.
pub(crate) fn file_operation(
    run: impl FnOnce(&mut Columns) -> crate::workspace::DriveResult<()>,
) -> NrText {
    let outcome = with_columns(run).unwrap_or(Ok(()));
    refusal_of(outcome)
}

/// The words of the refusal a file operation came to, as `file_operation` returns them.
fn refusal_of(outcome: crate::workspace::DriveResult<()>) -> NrText {
    static REFUSAL: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    watch_open_columns();
    let refusal = outcome.err().map(|error| error.say(interface_language()));
    NrText::lend_into(&REFUSAL, refusal.unwrap_or_default())
}

/// Whether a running terminal's row takes files dropped on it, by its session.
pub(crate) fn takes_references_now() -> impl Fn(&crate::workspace::Entry) -> bool {
    let running = running_sessions();
    move |entry| file_row(entry, &running).takes_references
}

/// The paths `paths` holds, one absolute path per line.
///
/// # Safety
/// `paths` must point to a NUL-terminated string.
unsafe fn listed_paths(paths: *const c_char) -> Vec<PathBuf> {
    // SAFETY: the caller passes a NUL-terminated string.
    ids_of(&unsafe { text_of(paths) })
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

/// Copies the open panel's choice of files and folders into the folder the tree's commands
/// act in (`Columns::import`). `paths` holds one absolute path per line. The copies are one
/// change to undo. Returns why not, or an empty text.
///
/// # Safety
/// `paths` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_folder_import(paths: *const c_char) -> NrText {
    // SAFETY: as documented.
    let sources = unsafe { listed_paths(paths) };
    file_operation(|columns| {
        let folder = columns.command_folder();
        columns.import(&folder, &sources)
    })
}

/// Copies files and folders dropped on the tree from another app into the folder a paste
/// goes to (`Columns::import_dropped`). `paths` holds one absolute path per line. The copies
/// are one change to undo. Returns why not, or an empty text.
///
/// # Safety
/// `paths` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_drive_import(paths: *const c_char) -> NrText {
    // SAFETY: as documented.
    let sources = unsafe { listed_paths(paths) };
    file_operation(|columns| columns.import_dropped(&sources))
}

/// Renames the file with `id` as typed. Returns why not, or an empty text.
///
/// # Safety
/// `id` and `title` must point to NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_folder_rename(id: *const c_char, title: *const c_char) -> NrText {
    // SAFETY: the caller passes NUL-terminated strings.
    let (id, title) = unsafe { (text_of(id), text_of(title)) };
    file_operation(|columns| columns.rename_id(&id, &title))
}

/// How many bytes the file with `id` holds on disk; 0 when it has gone.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_entry_size(id: *const c_char) -> u64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    with_columns(|columns| columns.workspace().path_of(&id).ok())
        .flatten()
        .and_then(|path| std::fs::metadata(path).ok())
        .map_or(0, |stat| stat.len())
}

/// Where the file with `id` is on disk, for a shell to read its picture or hand it to a
/// drag. Empty when the file has gone.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_entry_path(id: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    lend(
        with_columns(|columns| columns.workspace().path_of(&id).ok())
            .flatten()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

/// The PNG of the still of the 3D model whose id is `id` (`model_still::picture`): the picture
/// its row shows. Empty for any other file, and while the still is being drawn; asking starts it.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_model_still(id: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    let model = with_columns(|columns| {
        let workspace = columns.workspace();
        // Check the name first so only a 3D model's row pays for a look at the file on disk.
        let named_model = workspace
            .listed_path(&id)
            .and_then(Path::extension)
            .and_then(|extension| extension.to_str())
            .and_then(|extension| {
                crate::workspace::media_of_extension(&extension.to_ascii_lowercase())
            })
            == Some(crate::workspace::Media::Model);
        named_model.then(|| workspace.path_of(&id).ok()).flatten()
    })
    .flatten()
    .filter(|path| crate::workspace::media_of_file(path) == Some(crate::workspace::Media::Model));
    lend(
        model
            .and_then(|path| crate::model_still::picture(&path))
            .map(|file| file.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

/// What the details pane shows of the file filling the window.
struct OpenedDetails {
    id: String,
    path: String,
    title: String,
    kind: EntryKind,
    /// What stands above its name (`details::shows`).
    shows: crate::preview::details::Shows,
    bytes: u64,
    /// Its kind and size, as the pane says them under its name (`player::summary_line`).
    summary: String,
    /// A picture's or video's size as its file gives it (`details::Shown::media_pixel_size`).
    media_pixel_size: Option<(u32, u32)>,
    /// What the button under the words says (`details::button`), when there is one.
    button: Option<&'static str>,
}

/// How the open file stands while it is another computer's and is not here yet: it is asked for,
/// and the window hears when it is.
pub(crate) fn opened_awaited() -> Option<crate::remote::reach::Awaited> {
    let path = with_columns(|columns| {
        columns.computer()?;
        let opened = columns.opened()?;
        if matches!(opened.kind, EntryKind::Terminal | EntryKind::Web) {
            return None;
        }
        let id = opened.id.clone();
        columns.workspace().path_of(&id).ok()
    })
    .flatten()?;
    crate::remote::app::awaited(&path)
}

/// What the details pane says of a file that is not here yet, in place of its kind and size.
fn awaited_words(awaited: &crate::remote::reach::Awaited) -> String {
    use crate::remote::reach::Awaited;
    let (key, computer) = match awaited {
        Awaited::ComingFrom(computer) => (crate::strings::key::FILE_COMING, computer),
        Awaited::Beyond(computer) => (crate::strings::key::FILE_BEYOND, computer),
        Awaited::NotReadBy(computer) => (crate::strings::key::FILE_NOT_READ, computer),
    };
    crate::strings::format(interface_language(), key, &[("name", computer)])
}

fn opened_details() -> Option<OpenedDetails> {
    let awaited = opened_awaited();
    with_columns(|columns| {
        let opened = columns.opened()?.clone();
        let path = columns.workspace().path_of(&opened.id).ok()?;
        let stat = std::fs::metadata(&path).ok()?;
        // Only a plain file is read: what it is read as says whether the system draws it.
        let read = (opened.kind == EntryKind::File).then(|| crate::workspace::read_file(&path));
        let shows = match awaited {
            Some(_) => crate::preview::details::Shows::Glyph,
            None => crate::preview::details::shows(opened.kind, read.as_ref()),
        };
        // What a file still on its way from another computer is can't be told yet.
        let button = awaited
            .is_none()
            .then(|| {
                let is_theme = crate::skin::share::is_theme(&path);
                crate::preview::details::button(is_theme, read.as_ref())
            })
            .flatten()
            .map(|key| crate::strings::text(interface_language(), key));
        let details = crate::preview::player::Details {
            // The platform's own words for a file's kind.
            kind: (opened.kind != EntryKind::Folder)
                .then(|| columns.workspace().kind_description_at(&path))
                .flatten()
                .unwrap_or_else(|| crate::list::describe_kind(opened.kind).to_owned()),
            // A folder, and a document package listed as a file, have no one size to say.
            size: stat
                .is_file()
                .then(|| crate::list::format_size(Some(stat.len()))),
            ..crate::preview::player::Details::default()
        };
        Some(OpenedDetails {
            id: opened.id.clone(),
            path: path.to_string_lossy().into_owned(),
            title: opened.title.clone(),
            kind: opened.kind,
            shows,
            bytes: stat.len(),
            summary: awaited.as_ref().map_or_else(
                || crate::preview::player::summary_line(&details),
                awaited_words,
            ),
            media_pixel_size: media_pixel_size(shows, &path),
            button,
        })
    })
    .flatten()
}

/// What stands above a file's name in the details pane: the core's own type, which is
/// `#[repr(C)]`. A picture is read from `NrDetails::path` no larger than `picture_pixels` on a
/// side; the glyph is `NrDetails::glyph`.
pub use crate::preview::details::Shows as NrDetailsShows;

/// The details pane of the file filling the window (`details.rs`), as last loaded. The
/// preview playing its video or sound takes `file_bytes` as the whole of what it loads. Where
/// everything goes is `details_layout`. Text is valid until the next `nr_details_load`.
#[repr(C)]
pub struct NrDetails {
    pub id: NrText,
    pub path: NrText,
    pub glyph: NrText,
    pub shows: NrDetailsShows,
    pub plays: bool,
    pub picture_pixels: u32,
    pub file_bytes: u64,
    /// What the button under the words says; empty for none. Its press is
    /// `app_ffi::open_details_file`.
    pub button: NrText,
}

static DETAILS: std::sync::Mutex<Option<OpenedDetails>> = std::sync::Mutex::new(None);

/// Loads the details pane of the file filling the window into `out`. False when none is open.
///
/// # Safety
/// `out` must point to writable storage for one `NrDetails`.
#[no_mangle]
pub unsafe extern "C" fn nr_details_load(out: *mut NrDetails) -> bool {
    use crate::preview::details::Shows;
    let mut kept = DETAILS.relock();
    *kept = opened_details();
    let Some(details) = kept.as_ref() else {
        return false;
    };
    // SAFETY: the caller passes storage for one value; the text lives in `DETAILS`.
    unsafe {
        out.write(NrDetails {
            id: NrText::borrowing(&details.id),
            path: NrText::borrowing(&details.path),
            glyph: NrText::borrowing(
                with_columns(|columns| {
                    columns
                        .workspace()
                        .icon(&details.id, details.kind.holds_files())
                })
                .flatten()
                .unwrap_or_else(|| {
                    crate::list::file_glyph(
                        details.kind,
                        crate::workspace::FileFamily::of_path(std::path::Path::new(&details.path)),
                    )
                })
                .name(),
            ),
            shows: details.shows,
            plays: matches!(details.shows, Shows::Video | Shows::Sound),
            picture_pixels: crate::preview::details::picture_pixels(details.shows),
            file_bytes: details.bytes,
            button: NrText::borrowing(details.button.unwrap_or_default()),
        });
    }
    true
}

/// The details pane as last loaded laid out over `width` × `height` (`details::layout`), with
/// what is known of the picture or video (`media`), `fills` when it was opened to fill the tab;
/// none when no details are loaded.
pub(crate) fn details_layout(
    width: f64,
    height: f64,
    media: crate::preview::details::Media,
    fills: bool,
) -> Option<crate::preview::details::Layout> {
    let kept = DETAILS.relock();
    let details = kept.as_ref()?;
    let shown = crate::preview::details::Shown {
        kind: details.kind,
        shows: details.shows,
        title: &details.title,
        summary: &details.summary,
        language: interface_language(),
        media_pixel_size: details.media_pixel_size,
    };
    Some(crate::preview::details::layout(
        width,
        height,
        &shown,
        media,
        fills,
        &mut crate::text::typeset::width,
    ))
}

/// The display size in pixels of the picture or video at `path`, after its orientation, read
/// once per version of the file. It lets the details pane place the media before the picture
/// is decoded or the video plays (`details::layout`). `None` for any other file, or one whose
/// size cannot be read.
fn media_pixel_size(
    shows: crate::preview::details::Shows,
    path: &std::path::Path,
) -> Option<(u32, u32)> {
    use crate::preview::details::Shows;
    match shows {
        Shows::Picture => crate::media::picture_size_once(path),
        Shows::Video => crate::media::probe_once(path).dimensions,
        Shows::Sound | Shows::SystemPicture | Shows::Glyph => None,
    }
}

/// The frame shown at `seconds` of the video at `path`, as a picture no larger than
/// `max_pixels` on either side, turned as the video is shown: a card's or a row's thumbnail
/// (`media::still`), for every kind of video the drive plays. A `CGImage` the caller releases,
/// or null when the file has no video that decodes. It decodes, so call it off the main thread.
///
/// # Safety
/// `path` must point to a NUL-terminated string.
#[cfg(target_os = "macos")]
#[no_mangle]
pub unsafe extern "C" fn nr_video_still(
    path: *const c_char,
    seconds: f64,
    max_pixels: u32,
) -> *const c_void {
    // SAFETY: the caller passes a NUL-terminated string.
    let path = unsafe { text_of(path) };
    match crate::media::still(&path, seconds, max_pixels) {
        Ok(still) => still.into_raw(),
        Err(error) => {
            eprintln!("no still of {path}: {error}");
            std::ptr::null()
        }
    }
}

/// A video's still off a Mac: sRGB bytes rather than a `CGImage`.
#[cfg(not(target_os = "macos"))]
pub use crate::media::Still as VideoStill;

/// The frame shown at `seconds` of the video at `path`, as a picture no larger than
/// `max_pixels` on either side, turned as the video is shown (`media::still`), as
/// `nr_video_still` makes it on a Mac; `None` when the file has no video that decodes. It
/// decodes, so call it off the main thread.
#[cfg(not(target_os = "macos"))]
pub fn video_still(path: &str, seconds: f64, max_pixels: u32) -> Option<VideoStill> {
    crate::media::still(path, seconds, max_pixels)
        .map_err(|error| eprintln!("no still of {path}: {error}"))
        .ok()
}

/// The picture file at `path` read by the Windows Imaging Component, turned as its orientation
/// says, no larger than `max_pixels` on its long side and in sRGB, its alpha not multiplied in
/// (`media::windows::picture`): what a card, a row or the details pane shows of a picture on
/// Windows, an iPhone's HEIC among them. `None` when WIC cannot decode it. It decodes, so call
/// it off the main thread.
#[cfg(target_os = "windows")]
pub fn picture_thumbnail(path: &str, max_pixels: u32) -> Option<VideoStill> {
    crate::media::picture_thumbnail(path, max_pixels)
}

/// The file just opened that goes to its own application, once, as its path (empty when
/// there is none, and for the second press of a double click: `HandedOn`). The shell opens it.
/// A check never starts an application: with `NR_OPEN_LOG` naming a file the path is written
/// there, and in any other unattended run (`NR_DO`, `NR_SNAPSHOT_DIR`) to the error output;
/// either way the shell is handed nothing.
#[no_mangle]
pub extern "C" fn nr_take_opened_elsewhere() -> NrText {
    let path = take_opened_elsewhere();
    // A theme's file is this application's own: it is put on.
    if path.is_empty() || crate::app_ffi::open_skin(std::path::Path::new(&path)) {
        return lend(String::new());
    }
    let handed = crate::paths::plain(std::path::Path::new(&path));
    if !HANDED_ON.relock().hand(&handed, std::time::Instant::now()) {
        return lend(String::new());
    }
    if let Ok(log) = std::env::var("NR_OPEN_LOG") {
        use std::io::Write;
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .and_then(|mut file| writeln!(file, "{path}"));
        if let Err(error) = written {
            eprintln!("{log} was not written: {error}");
        }
        return lend(String::new());
    }
    if crate::launch::get().unattended {
        eprintln!("opened-elsewhere\t{path}");
        return lend(String::new());
    }
    lend(path)
}

fn take_opened_elsewhere() -> String {
    let path = with_columns(|columns| {
        let path = columns.take_opened_elsewhere()?;
        Some(path.to_string_lossy().into_owned())
    })
    .flatten();
    path.unwrap_or_default()
}

/// Why the folder the tree's commands act in takes no new files; `None` when it does.
pub(crate) fn folder_refusal() -> Option<&'static str> {
    let protection = with_columns(|columns| {
        let location = columns.command_folder();
        let workspace = columns.workspace();
        let directory = workspace.require_directory(&location).ok()?;
        workspace
            .protection_of(&directory)
            .filter(|protection| protection.protects_contents())
    })
    .flatten();
    protection.map(|protection| crate::strings::text(interface_language(), protection.words()))
}

/// A rectangle in points from its space's top-left corner, y downwards.
#[repr(C)]
pub struct NrRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Opens the film or video `id` in the folder shown and starts it playing as its view opens:
/// what the play button on its card does.
///
/// # Safety
/// `id` must be a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_folder_play(id: *const c_char) {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    with_columns(|columns| {
        if let Err(error) = columns.play_in_folder(&id) {
            eprintln!("the file did not open: {error}");
        }
    });
    watch_open_columns();
}

/// Whether the open file's view starts it playing as it opens (`nr_folder_play`). Asking
/// settles it: a view asks once, as it opens.
#[no_mangle]
pub extern "C" fn nr_opened_takes_play() -> bool {
    with_columns(Columns::take_starts_playing).unwrap_or(false)
}

/// One row of the tree. Text is valid until the next `nr_list_load`.
#[repr(C)]
pub struct NrListRow {
    pub title: NrText,
    pub file: NrFileRow,
    /// How many open folders the row is inside.
    pub depth: u32,
    /// Whether the row is a folder whose files are listed under it.
    pub expanded: bool,
    /// The id of the folder the row's file is in; empty for the drive's own folder.
    pub parent: NrText,
    /// Words standing in for an open folder's files; when not empty the row is no file.
    pub placeholder: NrText,
}

/// Lists the tree and returns how many rows it has.
#[no_mangle]
pub extern "C" fn nr_list_load() -> usize {
    let rows = with_columns(|columns| {
        let rows = columns.list_rows();
        columns.show_list(&rows);
        rows
    })
    .unwrap_or_default();
    let count = rows.len();
    *app().list_rows.relock() = rows;
    count
}

/// Fills `out` with one row of the tree as last loaded.
///
/// # Safety
/// `out` must point to writable storage for one `NrListRow`.
#[no_mangle]
pub unsafe extern "C" fn nr_list_row(index: usize, out: *mut NrListRow) -> bool {
    let rows = app().list_rows.relock();
    let Some(row) = rows.get(index) else {
        return false;
    };
    let session = running_session(&row.entry.id);
    // SAFETY: the caller passes storage for one row.
    unsafe {
        out.write(NrListRow {
            title: NrText::borrowing(&row.entry.title),
            file: file_row_with(&row.entry, session.as_ref(), row.icon),
            depth: row.depth,
            expanded: row.expanded,
            parent: NrText::borrowing(row.parent.folder_id.as_deref().unwrap_or("")),
            placeholder: NrText::borrowing(
                row.placeholder
                    .map_or("", |placeholder| placeholder.words(interface_language())),
            ),
        });
    }
    true
}

/// Opens the file with `id` that is in the folder with `parent_id` (empty: the drive's own),
/// as Return on its row does (`Columns::open_in`): a folder opens in place or closes, a file
/// shows beside the sidebar.
///
/// # Safety
/// Both arguments must point to NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_list_open_in(parent_id: *const c_char, id: *const c_char) {
    // SAFETY: the caller passes NUL-terminated strings.
    let (parent, id) = unsafe { (text_of(parent_id), text_of(id)) };
    let location = crate::workspace::Location {
        folder_id: (!parent.is_empty()).then_some(parent),
    };
    with_columns(|columns| {
        if let Err(error) = columns.open_in(&location, &id) {
            eprintln!("the file did not open: {error}");
        }
    });
    watch_open_columns();
}

/// Where the parts of a row sit across it (`list::RowLayout`).
#[repr(C)]
pub struct NrRowLayout {
    pub caret: f64,
    pub icon: f64,
    pub name: f64,
    pub rename: f64,
    pub placeholder: f64,
    /// The row's height, and its pitch.
    pub height: f64,
    /// The gap between one row's bar and the next: the bar is `height - gap` tall.
    pub gap: f64,
}

impl From<crate::list::RowLayout> for NrRowLayout {
    fn from(layout: crate::list::RowLayout) -> Self {
        Self {
            caret: layout.caret,
            icon: layout.icon,
            name: layout.name,
            rename: layout.rename,
            placeholder: layout.placeholder,
            height: layout.height,
            gap: layout.gap,
        }
    }
}

/// A row of the tree or of the sessions list, `depth` open folders deep in a sidebar `width`
/// wide, from the sidebar's left.
#[no_mangle]
pub extern "C" fn nr_list_row_layout(depth: u32, width: f64) -> NrRowLayout {
    crate::list::list_row_layout(depth, width).into()
}

/// The name on the chip that follows the pointer while `count` files are dragged, the first
/// named `first_title`.
///
/// # Safety
/// `first_title` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_drag_label(count: usize, first_title: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let title = unsafe { text_of(first_title) };
    lend(crate::list::drag_label(count, &title))
}

/// Opens the folder with `id` in place in the tree, or closes it.
///
/// # Safety
/// `id` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_list_toggle_expanded(id: *const c_char) {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    with_columns(|columns| columns.toggle_expanded(&id));
    watch_open_columns();
}

static PALETTE: std::sync::Mutex<Option<crate::commands::Palette>> = std::sync::Mutex::new(None);

/// The commands the palette offers: while a drive is open, the drive's and then one for each
/// running session; none in Settings.
fn palette_commands(bar: &[crate::menus::Menu]) -> Vec<crate::commands::Command> {
    if nr_settings_tab() >= 0 || with_columns(|_| ()).is_none() {
        return Vec::new();
    }
    let language = interface_language();
    let mut offered = crate::commands::drive_commands(bar, language);
    offered.extend(crate::commands::session_commands(
        &crate::sessions::ffi::running_now(),
        language,
    ));
    offered
}

fn with_palette<T: Default>(action: impl FnOnce(&mut crate::commands::Palette) -> T) -> T {
    PALETTE.relock().as_mut().map(action).unwrap_or_default()
}

/// The drive's files and folders for the palette to find, walked from now on a thread of its
/// own (`commands::files`); none in Settings or with no drive open.
fn palette_files() -> Option<crate::commands::Files> {
    if nr_settings_tab() >= 0 {
        return None;
    }
    with_columns(|columns| {
        let key = columns.computer().map(str::to_owned);
        let workspace = columns.workspace();
        let drive = workspace.root().to_owned();
        let hidden = workspace.hidden_shown();
        let there = key.and_then(|key| crate::remote::app::search(&key, hidden));
        let walk = there.unwrap_or_else(|| {
            crate::commands::files::Walk::start(
                drive.clone(),
                crate::commands::files::DotNames::as_tree(hidden),
                crate::notify_shown,
            )
        });
        let group = crate::strings::text(
            interface_language(),
            crate::strings::key::PALETTE_GROUP_FILES,
        );
        crate::commands::Files::new(walk, drive, workspace.icons().clone(), group)
    })
}

/// Opens the command palette (⌘K): every command offered now, the first lit, the menus' items and
/// the drive's files as they are walked. The commands stay as they are read here until it closes.
#[no_mangle]
pub extern "C" fn nr_palette_open() {
    let bar = crate::menus::ffi::menu_bar();
    let mut palette = crate::commands::Palette::open(palette_commands(&bar));
    palette.find_menus(crate::commands::menu_commands(&bar));
    if let Some(files) = palette_files() {
        palette.find_files(files);
    }
    *PALETTE.relock() = Some(palette);
}

/// Ranks the palette's rows again when more of the drive's files arrived since (`Palette::
/// refresh`); the window asks before each draw. Returns whether the rows changed.
#[no_mangle]
pub extern "C" fn nr_palette_refresh() -> bool {
    with_palette(crate::commands::Palette::refresh)
}

/// Scrolls the palette's list `by` points down, or up when negative. Returns whether it moved.
#[no_mangle]
pub extern "C" fn nr_palette_scroll(by: f64) -> bool {
    with_palette(|palette| palette.scroll_by(by))
}

#[no_mangle]
pub extern "C" fn nr_palette_close() {
    *PALETTE.relock() = None;
}

/// The palette's rows become the commands that match `query`, best first; the best is lit.
///
/// # Safety
/// `query` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_palette_search(query: *const c_char) {
    // SAFETY: the caller passes a NUL-terminated string.
    let query = unsafe { text_of(query) };
    with_palette(|palette| palette.search(&query));
}

/// Lays the palette out over a window `width` × `height` points (`Palette::layout`) and
/// returns where its parts sit (`commands::Parts`). `None` while it is closed.
pub fn palette_layout(width: f64, height: f64) -> Option<crate::commands::Parts> {
    with_palette(|palette| {
        palette.layout(width, height);
        Some(palette.parts(interface_language(), &mut crate::text::typeset::width))
    })
}

/// What a key did in the palette.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrPaletteKey {
    /// The palette does not take it.
    PassOn,
    /// It is drawn again.
    Redraw,
    /// It closes and the command `run` names runs.
    Run,
    Close,
}

/// A key in the palette: ↓, ↑, Return and Escape are its own. `run` is valid until the next
/// key that runs a command.
///
/// # Safety
/// `run` must point to writable storage for one `NrText`.
#[no_mangle]
pub unsafe extern "C" fn nr_palette_key(press: NrKeyPress, run: *mut NrText) -> NrPaletteKey {
    use crate::commands::{PaletteAnswer, PaletteKey};
    let key = match press.key {
        NrKey::Down => PaletteKey::Down,
        NrKey::Up => PaletteKey::Up,
        NrKey::Return => PaletteKey::Return,
        NrKey::Escape => PaletteKey::Escape,
        _ => return NrPaletteKey::PassOn,
    };
    match with_palette(|palette| Some(palette.key(key))) {
        Some(PaletteAnswer::Redraw) => NrPaletteKey::Redraw,
        Some(PaletteAnswer::Run(id)) => {
            static RUN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
            // SAFETY: the caller passes storage for one text.
            unsafe { run.write(NrText::lend_into(&RUN, id)) };
            NrPaletteKey::Run
        }
        Some(PaletteAnswer::Close) => NrPaletteKey::Close,
        None => NrPaletteKey::PassOn,
    }
}

/// Lights palette row `row`, which the pointer is over. Returns whether the lit row changed.
#[no_mangle]
pub extern "C" fn nr_palette_point(row: usize) -> bool {
    with_palette(|palette| palette.point(row))
}

/// What the palette's field shows while nothing is typed.
#[no_mangle]
pub extern "C" fn nr_palette_placeholder() -> NrText {
    NrText::borrowing(crate::commands::placeholder(interface_language()))
}

/// Shows the files whose names start with a dot, or hides them again.
pub(crate) fn toggle_hidden_files() {
    if let Some(Err(error)) = with_columns(Columns::toggle_hidden) {
        eprintln!("the folder did not show its hidden files: {error}");
    }
    watch_open_columns();
}

#[no_mangle]
pub extern "C" fn nr_tabs_count() -> usize {
    with_columns(|columns| columns.tab_count()).unwrap_or(0)
}

/// The active tab's place; as many as there are tabs, which is no tab's, while Home shows.
#[no_mangle]
pub extern "C" fn nr_tabs_active() -> usize {
    with_columns(|columns| columns.active_tab().unwrap_or(columns.tab_count())).unwrap_or(0)
}

/// Whether Home shows (`Columns::at_home`): the house in the title bar is lit.
#[no_mangle]
pub extern "C" fn nr_home_shows() -> bool {
    with_columns(|columns| columns.at_home()).unwrap_or(false)
}

/// The name a tab shows: the file or folder it holds, "Settings" for the Settings tab, or for a
/// tab showing one terminal, what its session is called (`sessions::ffi::tab_name`). Valid until the next call to this
/// function.
#[no_mangle]
pub extern "C" fn nr_tab_title(index: usize) -> NrText {
    static TITLE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let (title, terminal) = with_columns(|columns| {
        if columns.tab_kind(index) == 7 {
            let words =
                crate::strings::text(interface_language(), crate::strings::key::SETTINGS_TITLE);
            return (words.to_owned(), None);
        }
        let terminals = columns.tab_terminal_ids(index);
        let filled = columns.tab_kind(index) == 5 && terminals.len() == 1;
        (
            columns.tab_title(index),
            filled.then(|| terminals[0].clone()),
        )
    })
    .unwrap_or_default();
    // The columns are released before the sessions are read.
    let title = terminal
        .and_then(|id| crate::sessions::ffi::tab_name(&id, &title))
        .unwrap_or(title);
    NrText::lend_into(&TITLE, title)
}

/// Shows Home (`Columns::open_home`): what the home button and ⌘T do.
#[no_mangle]
pub extern "C" fn nr_home_open() {
    with_columns(|columns| columns.open_home());
    watch_open_columns();
}

#[no_mangle]
pub extern "C" fn nr_tab_select(index: usize) {
    with_columns(|columns| columns.select_tab(index));
    watch_open_columns();
}

/// Whether the tab at `index` holds a file another program opened that the person has not gone
/// to yet (`Columns::tab_unseen`): its tab shows a dot.
#[no_mangle]
pub extern "C" fn nr_tab_unseen(index: usize) -> bool {
    with_columns(|columns| columns.tab_unseen(index)).unwrap_or(false)
}

/// Whether there is a tab at `index` to close.
#[no_mangle]
pub extern "C" fn nr_tab_closable(index: usize) -> bool {
    index < nr_tabs_count()
}

/// The name of the glyph before a tab's title (`glyph::Glyph`), chosen by what the tab holds.
#[no_mangle]
pub extern "C" fn nr_tab_glyph(index: usize) -> NrText {
    NrText::borrowing(
        with_columns(|columns| columns.tab_glyph(index))
            .unwrap_or(crate::list::Glyph::File)
            .name(),
    )
}

/// What a tab filled by a terminal shows in place of its glyph: the mark of the agent
/// started in it, by name among the app's pictures (empty with none, which keeps the terminal
/// glyph, and for a tab holding anything else), and what its session is doing, as a row's
/// `terminal::activity` number (0 for none running).
#[repr(C)]
pub struct NrTabTerminal {
    pub logo: NrText,
    pub activity: u32,
}

#[no_mangle]
pub extern "C" fn nr_tab_terminal(index: usize) -> NrTabTerminal {
    let terminal =
        with_columns(|columns| columns.tab_terminal(index).map(|opened| opened.id.clone()))
            .flatten();
    let session = terminal.and_then(|id| running_session(&id));
    NrTabTerminal {
        logo: NrText::borrowing(session.as_ref().map_or("", RunningSession::logo)),
        activity: session.map_or(0, |session| session.activity),
    }
}

/// Whether a closed tab is kept to reopen.
#[no_mangle]
pub extern "C" fn nr_tab_reopenable() -> bool {
    with_columns(|columns| columns.can_reopen_closed_tab()).unwrap_or(false)
}

/// Brings back the tab closed last (`Columns::reopen_closed_tab`) and makes it active.
#[no_mangle]
pub extern "C" fn nr_tab_reopen_closed() {
    with_columns(|columns| columns.reopen_closed_tab());
    watch_open_columns();
}

/// Closes a tab; Home shows after the last. A session it showed runs on and stays in the
/// sessions list: only the person ends one, by its X or End Session.
#[no_mangle]
pub extern "C" fn nr_tab_close(index: usize) {
    with_columns(|columns| columns.close_tab(index));
    watch_open_columns();
}

#[no_mangle]
pub extern "C" fn nr_history_can_go_back() -> bool {
    with_columns(|columns| columns.can_go_back()).unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn nr_history_can_go_forward() -> bool {
    with_columns(|columns| columns.can_go_forward()).unwrap_or(false)
}

/// Back by its keys: the page before in the web page the tab shows, else what the tab showed
/// before.
#[no_mangle]
pub extern "C" fn nr_history_back() {
    with_columns(|columns| columns.go_back());
    watch_open_columns();
}

#[no_mangle]
pub extern "C" fn nr_history_forward() {
    with_columns(|columns| columns.go_forward());
    watch_open_columns();
}

/// Whether the title bar's Back and Forward have anything to show: what the tab showed before
/// and after. A web page's own history is its row's to walk.
#[no_mangle]
pub extern "C" fn nr_tab_can_go_back() -> bool {
    with_columns(|columns| columns.tab_can_go_back()).unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn nr_tab_can_go_forward() -> bool {
    with_columns(|columns| columns.tab_can_go_forward()).unwrap_or(false)
}

/// The title bar's Back and Forward.
#[no_mangle]
pub extern "C" fn nr_tab_back() {
    with_columns(|columns| columns.tab_back());
    watch_open_columns();
}

#[no_mangle]
pub extern "C" fn nr_tab_forward() {
    with_columns(|columns| columns.tab_forward());
    watch_open_columns();
}

/// How long the tree took to list last, in microseconds.
static LISTING_TOOK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long the folder watch rests before it tells of the next change (`FolderWatch::resting`):
/// nine times as long as the tree took to list, so a program that writes thousands of files into
/// an open folder takes a tenth of the window's time at most, whatever the folder's size. A
/// second at the longest, and never so short that a burst of writes is told one by one.
fn rest_after_listing() -> std::time::Duration {
    let took =
        std::time::Duration::from_micros(LISTING_TOOK.load(std::sync::atomic::Ordering::Relaxed));
    let (least, most) = (
        std::time::Duration::from_millis(100),
        std::time::Duration::from_secs(1),
    );
    (took * 9).clamp(least, most)
}

/// Lists the tree again, after a folder changed on disk.
#[no_mangle]
pub extern "C" fn nr_columns_refresh() {
    let began = std::time::Instant::now();
    list_again();
    let took = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
    LISTING_TOOK.store(took, std::sync::atomic::Ordering::Relaxed);
}

fn list_again() {
    with_columns(|columns| {
        if let Err(error) = columns.refresh() {
            eprintln!("the drive did not refresh: {error}");
        }
    });
    // Expanded folders can move while the window stays open.
    watch_open_columns();
}

/// Fills `out` with the file filling the window. Returns false when none is open. The text is
/// valid as `nr_column_row`'s is.
///
/// # Safety
/// `out` must point to writable storage for one `NrOpened`.
#[no_mangle]
pub unsafe extern "C" fn nr_opened(out: *mut NrOpened) -> bool {
    with_columns(|columns| {
        let Some(opened) = columns.opened() else {
            return false;
        };
        // SAFETY: the caller passes storage for one value.
        unsafe {
            out.write(NrOpened {
                title: NrText::borrowing(&opened.title),
                kind: file_kind(opened.kind),
            });
        }
        true
    })
    .unwrap_or(false)
}

/// The largest Markdown file the window reads to draw a page.
pub(crate) const PAGE_MAX_BYTES: u64 = 1024 * 1024;

/// Reads the page filling the window from its file. Returns how many blocks it has, or -1
/// when no page is open or its file cannot be read. Text from `nr_page_*` is valid until the
/// next `nr_page_load`. A page already shown follows its file instead (`follow_page_file`),
/// so a change someone else made merges with any of its own not yet written.
#[no_mangle]
pub extern "C" fn nr_page_load() -> i64 {
    let opened = with_columns(opened_as_page).flatten();
    if let Some(PageRead::Editable { id, path, .. }) = &opened {
        if page_shows(id) && read_page_file(path).is_some() {
            follow_page_file();
            return app()
                .page
                .relock()
                .as_ref()
                .map_or(-1, |page| page.blocks.len() as i64);
        }
    }
    let mut page = app().page.relock();
    let mut file = app().page_file.relock();
    match opened {
        Some(PageRead::Editable { id, title, path }) => match read_page_file(&path) {
            Some(markdown) => keep_page(&mut page, &mut file, id, &title, markdown),
            None => {
                *page = None;
                *file = None;
            }
        },
        Some(PageRead::ProtectedPage { title, path }) => {
            let shown = crate::workspace::read_text_file(&path).map(|text| {
                crate::page::Page::from_file(
                    &title,
                    &text,
                    interface_language(),
                    &mut crate::page::create_block_id,
                )
            });
            show_read_only(&mut page, &mut file, shown);
        }
        None => {
            *page = None;
            *file = None;
        }
    }
    page.as_ref().map_or(-1, |page| page.blocks.len() as i64)
}

/// How the file filling the window reads as a page.
enum PageRead {
    /// A page file, kept with its text so that edits reach it (`edit_page`).
    Editable {
        id: String,
        title: String,
        path: PathBuf,
    },
    /// A page whose file the system protects, or that a link leads to from outside the drive:
    /// it reads as a page that cannot be typed in.
    ProtectedPage { title: String, path: PathBuf },
}

/// The file filling the window as a page, or none when it is not one.
fn opened_as_page(columns: &mut Columns) -> Option<PageRead> {
    let opened = columns.opened()?.clone();
    let path = columns.workspace().path_of(&opened.id).ok()?;
    match opened.kind {
        EntryKind::Page if columns.workspace().protection_of(&path).is_some() => {
            Some(PageRead::ProtectedPage {
                title: opened.title,
                path,
            })
        }
        EntryKind::Page => Some(PageRead::Editable {
            id: opened.id,
            title: opened.title,
            path,
        }),
        _ => None,
    }
}

/// The Markdown of the page file at `path`, when it is no larger than `PAGE_MAX_BYTES` and
/// reads.
fn read_page_file(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > PAGE_MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Shows the page read from the file `id` named `title`, its text `markdown`.
fn keep_page(
    page: &mut Option<crate::page::Page>,
    file: &mut Option<(String, String)>,
    id: String,
    title: &str,
    markdown: String,
) {
    *page = Some(crate::page::Page::from_file(
        title,
        &markdown,
        interface_language(),
        &mut crate::page::create_block_id,
    ));
    *file = Some((id, markdown));
    // The file changed under the recorded steps.
    app().page_history.relock().clear();
}

/// Shows `shown`, a page that cannot be typed in. No file is kept for it, so no edit reaches it
/// (`edit_page`).
fn show_read_only(
    page: &mut Option<crate::page::Page>,
    file: &mut Option<(String, String)>,
    shown: Option<crate::page::Page>,
) {
    *page = shown;
    *file = None;
    app().page_history.relock().clear();
}

/// Whether the page shown is file `id`'s, which it can write.
fn page_shows(id: &str) -> bool {
    let shown = app().page.relock().is_some();
    shown
        && app()
            .page_file
            .relock()
            .as_ref()
            .is_some_and(|(open, _)| open == id)
}

/// Where the page file `id` is now, and the name its page goes by while it states no title.
fn page_file_now(id: &str) -> Option<(PathBuf, String)> {
    let path = with_columns(|columns| columns.workspace().path_of(id).ok()).flatten()?;
    let name = path.file_name()?.to_string_lossy();
    let name = crate::workspace::format_title(&name).to_owned();
    Some((path, name))
}

/// Brings the open page up to its file when someone else changed the file since the page last
/// read or wrote it: their change and the page's own not yet written are both kept
/// (`page::merge`), and the result is written back when it holds something of the page's the
/// file lacks. The undo steps are forgotten, as when a file changes under a page. A file only
/// renamed renames the page (`follow_page_name`). Returns where each of the page's blocks went;
/// `None` when the file had not changed, or cannot be read as a page, which leaves the page as
/// it is.
pub(crate) fn follow_page_file() -> Option<Vec<Option<usize>>> {
    let app = app();
    let (id, base) = app.page_file.relock().clone()?;
    let (path, name) = page_file_now(&id)?;
    let disk = read_page_file(&path)?;
    if disk == base {
        return follow_page_name(&name);
    }
    // A file without a title line is titled by its name, which is the page's title.
    let title = app.page.relock().as_ref()?.title.clone();
    let read = |title: &str, text: &str| {
        crate::page::Page::from_file(
            title,
            text,
            interface_language(),
            &mut crate::page::create_block_id,
        )
    };
    let (moved, merged) = {
        let mut page = app.page.relock();
        let mut file = app.page_file.relock();
        // Followed meanwhile by another call.
        if file.as_ref() != Some(&(id.clone(), base.clone())) {
            return None;
        }
        let (base, theirs) = (read(&title, &base), read(&name, &disk));
        let merged = crate::page::merge::merge(&base, page.as_ref()?, theirs);
        let text = merged.page.to_file();
        *page = Some(merged.page);
        *file = Some((id.clone(), disk.clone()));
        app.page_history.relock().clear();
        (merged.moved, text)
    };
    if merged != disk {
        write_page_file(&id, merged);
    }
    Some(moved)
}

/// Titles the open page by `name`, what its file is called now, when it was renamed from outside
/// the page (`Page::renamed`): in the tree, or by another program. Left with the title of before,
/// the page would give its file the old name back as soon as the person left the title. Its blocks
/// and undo steps stay as they are. Returns what `follow_page_file` does.
fn follow_page_name(name: &str) -> Option<Vec<Option<usize>>> {
    let mut page = app().page.relock();
    let page = page.as_mut()?;
    page.title = page.renamed(name)?.to_owned();
    Some((0..page.blocks.len()).map(Some).collect())
}

/// Writes `text` as the open page's file `id`, only while the file still holds what the page
/// last read or wrote: what someone else wrote meanwhile is never written over, and the page
/// merges it in when it next follows its file (`follow_page_file`). Returns whether it was
/// written.
fn write_page_file(id: &str, text: String) -> bool {
    let app = app();
    let base = app
        .page_file
        .relock()
        .as_ref()
        .filter(|(open, _)| open == id)
        .map(|(_, base)| base.clone());
    let Some(base) = base else {
        return false;
    };
    let written = with_columns(|columns| {
        let path = columns.workspace().path_of(id).ok()?;
        file_holds(&path, &base).then(|| columns.workspace().write_text(id, &text))
    })
    .flatten();
    match written {
        Some(Ok(())) => {
            *app.page_file.relock() = Some((id.to_owned(), text));
            true
        }
        Some(Err(error)) => {
            eprintln!("the page was not saved: {error}");
            false
        }
        None => false,
    }
}

/// Whether someone else changed the open page's file since the page last read or wrote it, or
/// gave it another name than the page shows.
fn page_file_changed() -> bool {
    let Some((id, base)) = app().page_file.relock().clone() else {
        return false;
    };
    let Some((path, name)) = page_file_now(&id) else {
        return false;
    };
    let page = app().page.relock();
    let renamed = page.as_ref().and_then(|page| page.renamed(&name));
    renamed.is_some() || !file_holds(&path, &base)
}

/// Whether the file at `path` holds exactly `text`.
fn file_holds(path: &Path, text: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|stat| stat.len() == text.len() as u64)
        && std::fs::read(path).is_ok_and(|bytes| bytes == text.as_bytes())
}

/// Whether the open page cannot be typed in: a plain-text file read as a page.
pub fn page_read_only() -> bool {
    let shown = app().page.relock().is_some();
    shown && app().page_file.relock().is_none()
}

/// How the open file is shown when it is a text file that is not a page file; `None` when it
/// is not one (no file is open, it is another kind, it is not read as text: a NUL byte, not
/// UTF-8) or is too large to read whole (`long::ffi::opened_form`).
pub(crate) fn opened_text_form() -> Option<crate::workspace::TextForm> {
    with_opened_text(|form, _| form)
}

/// The open delimited text file (`TextForm::Table`) or Excel workbook (`opened_workbook_path`)
/// as a table, or the open database (`opened_database_path`) as its tables. A workbook or
/// database that cannot be read is `Table::Unreadable`; `None` when no such file is open. Of a
/// delimited file too large to read whole it is what is counted so far (`Table::Long`). Its
/// view is laid out from this (`window::ffi::table_view`).
pub fn opened_table() -> Option<crate::sheets::layout::Table> {
    let table = if let Some(path) = opened_database_path() {
        Some(crate::sheets::database::table(&path))
    } else if let Some(path) = opened_workbook_path() {
        Some(read_workbook(&path))
    } else {
        opened_delimited()
            .map(|(_, name, text)| {
                crate::sheets::layout::Table::Sheets(crate::sheets::spreadsheet::read(&name, &text))
            })
            .or_else(crate::long::ffi::opened_table)
    };
    OPENED_TABLE.relock().clone_from(&table);
    table
}

/// The open text file when it is shown as `form`: its id, its name and its text.
fn opened_text_as(form: crate::workspace::TextForm) -> Option<(String, String, String)> {
    let (shown, text) = opened_text()?;
    if shown != form {
        return None;
    }
    let (id, name) = with_columns(|columns| {
        columns
            .opened()
            .map(|opened| (opened.id.clone(), opened.title.clone()))
    })
    .flatten()?;
    Some((id, name, text))
}

/// The open delimited text file (`TextForm::Table`): its id, its name and its text.
pub(crate) fn opened_delimited() -> Option<(String, String, String)> {
    opened_text_as(crate::workspace::TextForm::Table)
}

/// The open file shown as its text (`TextForm::Source` or `TextForm::Prose`): its id and its
/// text.
pub(crate) fn opened_source() -> Option<(String, String)> {
    use crate::workspace::TextForm;
    opened_text_as(TextForm::Source)
        .or_else(|| opened_text_as(TextForm::Prose))
        .map(|(id, _, text)| (id, text))
}

/// Replaces the text of the listed file `id` (`write_file`), or of what a file shown as its
/// source holds as text. False when it was not written.
pub(crate) fn write_text_file(id: &str, text: &str) -> bool {
    // The source of a file that is not text is the text inside it: the rest keeps its bytes.
    let held = with_columns(|columns| columns.workspace().path_of(id).ok())
        .flatten()
        .filter(|_| SHOWN_AS_TEXT.relock().contains(id))
        .and_then(|path| HoldsText::of(&path));
    match held {
        Some((holds, bytes)) => holds
            .with_text(&bytes, text)
            .is_some_and(|file| write_file(id, &file)),
        None => write_file(id, text.as_bytes()),
    }
}

/// Replaces the contents of the listed file `id` (`Workspace::write_bytes`) and forgets the
/// open text as last read, so the next read is of what was written. False when it was not
/// written.
pub(crate) fn write_file(id: &str, bytes: &[u8]) -> bool {
    write_file_within(id, None, bytes)
}

/// `write_file`, for the file named `within` the listed package folder `id` when one is named.
pub(crate) fn write_file_within(id: &str, within: Option<&str>, bytes: &[u8]) -> bool {
    let written = with_columns(|columns| columns.workspace().write_bytes_within(id, within, bytes));
    *OPENED_TEXT.relock() = None;
    match written {
        Some(Ok(())) => true,
        Some(Err(error)) => {
            eprintln!("the file was not saved: {error}");
            false
        }
        None => false,
    }
}

/// The open file's id.
pub(crate) fn opened_file_id() -> Option<String> {
    opened_id()
}

/// The sheet last chosen, by the id of the file it was chosen in.
static TABLE_SHEET: std::sync::Mutex<Option<(String, usize)>> = std::sync::Mutex::new(None);

fn opened_id() -> Option<String> {
    with_columns(|columns| columns.opened().map(|opened| opened.id.clone())).flatten()
}

/// The sheet of the open table to show: the one last chosen in it while the file still has
/// it, else the first. Delimited text is one sheet.
#[no_mangle]
pub extern "C" fn nr_table_sheet() -> usize {
    use crate::sheets::layout::Table;
    let chosen = TABLE_SHEET.relock().clone();
    let sheets = |table: Table| match table {
        Table::Sheets(workbook) | Table::Database(workbook) | Table::Long(workbook) => {
            workbook.sheets.len()
        }
        Table::Unreadable(_) => 0,
    };
    let count = match (opened_database_path(), opened_workbook_path()) {
        (Some(path), _) => sheets(crate::sheets::database::table(&path)),
        (None, Some(path)) => sheets(read_workbook(&path)),
        (None, None) => 1,
    };
    match (chosen, opened_id()) {
        (Some((id, sheet)), Some(opened)) if id == opened && sheet < count => sheet,
        _ => 0,
    }
}

/// Shows sheet `sheet` of the open table, as a press on its tab does.
#[no_mangle]
pub extern "C" fn nr_table_choose_sheet(sheet: usize) {
    *TABLE_SHEET.relock() = opened_id().map(|id| (id, sheet));
}

/// The open file's path when it is a 3D model shown as a still (a `.glb`, or a mesh `mesh`
/// reads, by its name); empty otherwise.
#[no_mangle]
pub extern "C" fn nr_opened_model_path() -> NrText {
    let path = with_columns(|columns| {
        let opened = columns.opened()?.clone();
        let model = crate::workspace::media_of_extension(
            &std::path::Path::new(&opened.title)
                .extension()
                .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default(),
        ) == Some(crate::workspace::Media::Model);
        if opened.kind != EntryKind::File || !model {
            return None;
        }
        columns.workspace().path_of(&opened.id).ok()
    })
    .flatten();
    lend(
        path.map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

/// The open file's path when it is an HTML page that runs as a page (`FileRead::Html`: an
/// HTML file outside a film's `scenes` folder); empty otherwise. The shell runs it in the
/// system's web view with its own folder served and the network closed.
pub(crate) fn opened_html_path() -> String {
    if opened_as_text() == Some(true) {
        return String::new();
    }
    let path = opened_file().map(|(_, _, path)| path).filter(|path| {
        matches!(
            crate::workspace::read_file(path),
            crate::workspace::FileRead::Html
        )
    });
    path.map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The files the person asked to see as their text, by id, until the app quits. Such a file
/// is typed in like any other text (ADR-0015) in place of its own view.
static SHOWN_AS_TEXT: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// The open file's id, name and path, when a file that is not a page or a session is open.
fn opened_file() -> Option<(String, String, PathBuf)> {
    with_columns(|columns| {
        let opened = columns.opened()?.clone();
        // A picture can be text (SVG), and a sound or a film can hold text (`HoldsText`).
        if !matches!(
            opened.kind,
            EntryKind::File | EntryKind::Image | EntryKind::Audio | EntryKind::Video
        ) {
            return None;
        }
        let path = columns.workspace().path_of(&opened.id).ok()?;
        Some((opened.id, opened.title, path))
    })
    .flatten()
}

/// How the open file is turned a quarter turn (`turn::Turns`), when it is a picture or a film
/// that says which way up it is.
pub(crate) fn opened_turns() -> Option<crate::turn::Turns> {
    use crate::turn::Turns;
    with_columns(|columns| {
        let opened = columns.opened()?;
        let turns = Turns::of_name(&opened.title)?;
        // A raw photo and a Photoshop document are listed as files and drawn as a page.
        let listed = match turns {
            Turns::Raw | Turns::Photoshop => opened.kind == EntryKind::File,
            _ => matches!(opened.kind, EntryKind::Image | EntryKind::Video),
        };
        listed.then_some(turns)
    })
    .flatten()
}

/// Turns the open picture or film a quarter turn (`turn`). False when it was not turned.
pub(crate) fn turn_opened(clockwise: bool) -> bool {
    use crate::turn::Turns;
    let Some(turns) = opened_turns() else {
        return false;
    };
    let Some((id, path)) = with_columns(|columns| {
        let id = columns.opened()?.id.clone();
        let path = columns.workspace().path_of(&id).ok()?;
        Some((id, path))
    })
    .flatten() else {
        return false;
    };
    let turned = match turns {
        Turns::Film => crate::turn::turn_film(&path, clockwise),
        Turns::Jpeg
        | Turns::Tiff
        | Turns::Png
        | Turns::WebP
        | Turns::Bmp
        | Turns::Gif
        | Turns::Heic
        | Turns::Raw
        | Turns::Photoshop => std::fs::read(&path)
            .ok()
            .and_then(|bytes| turns.picture_turned(&bytes, clockwise))
            .is_some_and(|file| write_file(&id, &file)),
    };
    if turned {
        *app().redraws.relock() += 1;
    }
    turned
}

/// The largest file that is not text whose text is read out of it to show as its source.
const HELD_TEXT_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// A file that is not text but holds text a person can type in: a binary glTF model its JSON
/// (`mesh::glb_json`), a binary PLY its header and a binary STL its name, a sound file what it says of itself (`tags::said`).
#[derive(Clone, Copy)]
pub(crate) enum HoldsText {
    Model,
    Header,
    Name,
    Tags,
    FontNames,
    FilmTitle,
    AppleText,
}

impl HoldsText {
    /// How the file at `path` holds text, with its bytes, when it is small enough to hold in
    /// memory.
    pub(crate) fn of(path: &Path) -> Option<(Self, Vec<u8>)> {
        let holds = Self::named(path)?;
        let small = std::fs::metadata(path).ok()?.len() <= HELD_TEXT_MAX_BYTES;
        Some((holds, small.then(|| std::fs::read(path).ok()).flatten()?))
    }

    /// Whether the text is labelled lines, one fact of the file a line (`source::fields`).
    pub(crate) fn labelled(self) -> bool {
        match self {
            Self::Tags | Self::FontNames | Self::FilmTitle => true,
            Self::Model | Self::Header | Self::Name | Self::AppleText => false,
        }
    }

    /// How a file named as `path` holds text, by its name alone.
    fn named(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match extension.as_str() {
            "glb" => Self::Model,
            "ply" => Self::Header,
            "stl" => Self::Name,
            "ttf" | "otf" => Self::FontNames,
            "mkv" | "webm" => Self::FilmTitle,
            "key" | "pages" | "numbers" => Self::AppleText,
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" => Self::Tags,
            _ => return None,
        })
    }

    pub(crate) fn text(self, bytes: &[u8]) -> Option<String> {
        match self {
            Self::Model => crate::mesh::glb_json(bytes),
            Self::Header => crate::mesh::ply_header(bytes),
            Self::Name => crate::mesh::stl_name(bytes),
            Self::FontNames => crate::fontname::said(bytes),
            Self::FilmTitle => crate::filmtitle::said(bytes),
            Self::AppleText => crate::deck::iwa::said(bytes),
            Self::Tags => crate::tags::said(bytes),
        }
    }

    /// `bytes` holding `text` instead, the rest of the file as it was.
    pub(crate) fn with_text(self, bytes: &[u8], text: &str) -> Option<Vec<u8>> {
        match self {
            Self::Model => crate::mesh::glb_with_json(bytes, text),
            Self::Header => crate::mesh::ply_with_header(bytes, text),
            Self::Name => crate::mesh::stl_with_name(bytes, text),
            Self::FontNames => crate::fontname::with_said(bytes, text),
            Self::FilmTitle => crate::filmtitle::with_said(bytes, text),
            Self::AppleText => crate::deck::iwa::with_said(bytes, text),
            Self::Tags => crate::tags::with_said(bytes, text),
        }
    }
}

/// Whether the open file is shown as text it holds about itself in labelled lines
/// (`HoldsText::labelled`), which its view shows as a form.
pub(crate) fn opened_holds_fields() -> bool {
    opened_names_details()
        && opened_file().is_some_and(|(id, _, _)| SHOWN_AS_TEXT.relock().contains(&id))
}

/// Whether the text the open file holds is what it says about itself in labelled lines: a
/// sound's tags, a font's names, a film's title.
pub(crate) fn opened_names_details() -> bool {
    opened_file()
        .and_then(|(_, _, path)| HoldsText::named(&path))
        .is_some_and(HoldsText::labelled)
}

/// What the open file's form says under a value the file could not take, in the interface
/// language: a film's title has only the room it was given, and any other value was one the
/// file's format cannot hold.
pub(crate) fn opened_field_refusal() -> &'static str {
    let film = opened_file()
        .and_then(|(_, _, path)| HoldsText::named(&path))
        .is_some_and(|holds| matches!(holds, HoldsText::FilmTitle));
    let key = if film {
        crate::strings::key::FIELDS_NO_ROOM
    } else {
        crate::strings::key::FIELDS_REFUSED
    };
    crate::strings::text(interface_language(), key)
}

/// What the file at `path` says as its source: its text, or the text it holds (`HoldsText`).
fn source_text(path: &Path) -> Option<String> {
    crate::workspace::read_raw_text(path).or_else(|| {
        let (holds, bytes) = HoldsText::of(path)?;
        holds
            .text(&bytes)
            .filter(|text| text.len() as u64 <= crate::workspace::TEXT_PREVIEW_MAX_BYTES)
    })
}

/// Whether the open file is shown as its text in place of its own view. `None` when it has
/// no other view to leave (it is shown as its text anyway) or is not text: an HTML page, a
/// picture drawn from text (SVG), a 3D model written as text, a table of delimited text,
/// contacts and events are text; a photograph or a workbook is not.
pub(crate) fn opened_as_text() -> Option<bool> {
    // A session has the one view.
    if session_in_front().is_some() {
        return None;
    }
    let (id, _, path) = opened_file()?;
    if SHOWN_AS_TEXT.relock().contains(&id) {
        return Some(true);
    }
    let own_view = crate::remote::change::has_own_view(&path);
    let is_text = || crate::workspace::is_long_text(&path) || source_text(&path).is_some();
    (own_view && is_text()).then_some(false)
}

/// The session the window shows, when it shows one: of sessions tiled together, the one with
/// the keyboard.
fn session_in_front() -> Option<String> {
    let opened = opened_session()?.id;
    let front = app()
        .shown_terminals
        .relock()
        .front_file()
        .map(str::to_owned);
    Some(front.unwrap_or(opened))
}

/// Shows the open file as its text, or in its own view again. False when it has only one of
/// the two (`opened_as_text`), as a session has.
pub(crate) fn toggle_as_text() -> bool {
    let Some(shown) = opened_as_text() else {
        return false;
    };
    let Some((id, _, _)) = opened_file() else {
        return false;
    };
    {
        let mut as_text = SHOWN_AS_TEXT.relock();
        if shown {
            as_text.remove(&id);
        } else {
            as_text.insert(id);
        }
    }
    // The open file is shown another way: it is read again and its view is made again.
    *OPENED_TEXT.relock() = None;
    *app().redraws.relock() += 1;
    true
}

/// The open file's path when it is a workbook shown as a table: an `.xlsx`, `.xlsm` or `.ods`
/// of at most 16 MB (a larger one opens in its own application).
pub(crate) fn opened_workbook_path() -> Option<std::path::PathBuf> {
    let path = with_columns(|columns| {
        let opened = columns.opened()?.clone();
        if opened.kind != EntryKind::File
            || !crate::sheets::workbook::is_workbook_name(&opened.title)
        {
            return None;
        }
        columns.workspace().path_of(&opened.id).ok()
    })
    .flatten()?;
    let stat = std::fs::metadata(&path).ok()?;
    (stat.is_file() && stat.len() <= crate::sheets::workbook::FILE_MAX_BYTES).then_some(path)
}

/// The open file's path when it is a SQLite database (`database::is_database`), whatever its
/// name: its view shows its tables.
pub(crate) fn opened_database_path() -> Option<std::path::PathBuf> {
    let path = with_columns(|columns| {
        let opened = columns.opened()?.clone();
        if opened.kind != EntryKind::File {
            return None;
        }
        columns.workspace().path_of(&opened.id).ok()
    })
    .flatten()?;
    crate::sheets::database::is_database(&path).then_some(path)
}

/// A workbook read: its path, size and time, and the table it is.
type WorkbookRead = (
    std::path::PathBuf,
    u64,
    Option<std::time::SystemTime>,
    crate::sheets::layout::Table,
);

/// The workbook at `path` as a table, read once per version of the file (its size and time):
/// the view asks again on every change of the window.
fn read_workbook(path: &std::path::Path) -> crate::sheets::layout::Table {
    static READ: std::sync::Mutex<Option<WorkbookRead>> = std::sync::Mutex::new(None);
    let stat = std::fs::metadata(path).ok();
    let version = (
        stat.as_ref().map_or(0, |stat| stat.len()),
        stat.and_then(|stat| stat.modified().ok()),
    );
    let mut read = READ.relock();
    if let Some((known, size, modified, table)) = read.as_ref() {
        if known == path && (*size, *modified) == version {
            return table.clone();
        }
    }
    let table = match crate::sheets::workbook::read(path) {
        Ok(workbook) => crate::sheets::layout::Table::Sheets(workbook),
        Err(failure) => {
            eprintln!("the workbook was not read: {}", failure.0);
            crate::sheets::layout::Table::Unreadable(crate::sheets::layout::Held::Workbook)
        }
    };
    *read = Some((path.to_path_buf(), version.0, version.1, table.clone()));
    table
}

/// The open table as `opened_table` last read it, for its view's layout (`sheets::layout`).
static OPENED_TABLE: std::sync::Mutex<Option<crate::sheets::layout::Table>> =
    std::sync::Mutex::new(None);

pub(crate) fn with_opened_table<T>(
    action: impl FnOnce(&crate::sheets::layout::Table) -> T,
) -> Option<T> {
    OPENED_TABLE.relock().as_ref().map(action)
}

/// The open text file's text (`opened_text_form` is some), valid until the next call that
/// lends text; empty otherwise.
#[no_mangle]
pub extern "C" fn nr_opened_text() -> NrText {
    lend(opened_text().map(|(_, text)| text).unwrap_or_default())
}

/// The grammar that colours the open file, by its kind (`highlight::language`), for the shell
/// to colour its text with off the window's thread (`highlight::colour`): empty when the file
/// stays plain (no grammar for its kind, no file open). Valid until the next call that lends
/// text.
#[no_mangle]
pub extern "C" fn nr_opened_syntax_language() -> NrText {
    let title =
        with_columns(|columns| columns.opened().map(|opened| opened.title.clone())).flatten();
    let language =
        title.and_then(|title| crate::highlight::language(crate::list::name_extension(&title)));
    lend(language.unwrap_or_default().to_owned())
}

fn opened_text() -> Option<(crate::workspace::TextForm, String)> {
    with_opened_text(|form, text| (form, text.to_owned()))
}

/// Identifies a version of the open text file: its id and title (the title chooses how it is
/// shown), its path, and its size and last change on disk.
#[derive(PartialEq)]
struct TextStamp {
    id: String,
    title: String,
    path: PathBuf,
    bytes: u64,
    /// None where the system keeps no time of change: such a file is read every time.
    modified: Option<std::time::SystemTime>,
}

/// What is held of an open text file.
enum HeldText {
    /// All of it.
    Whole(String),
    /// The piece in view of one too large to hold (`long`).
    Long(crate::long::ffi::Opened),
}

/// The open text file as last read, with its stamp; `None` inside when it is not read as
/// text (a NUL byte, or not UTF-8 in a file short enough to read whole).
type ReadText = (TextStamp, Option<(crate::workspace::TextForm, HeldText)>);

/// The open text file as last read: read again only when its stamp changes, not at every
/// change of the columns.
static OPENED_TEXT: std::sync::Mutex<Option<ReadText>> = std::sync::Mutex::new(None);

/// `action` with how the open text file is shown and its text, when a text file that is not
/// a page file is open (`opened_text_form`) and is short enough to be read whole.
fn with_opened_text<T>(action: impl FnOnce(crate::workspace::TextForm, &str) -> T) -> Option<T> {
    with_held_text(|form, held| match held {
        HeldText::Whole(text) => Some(action(form, text)),
        HeldText::Long(_) => None,
    })
    .flatten()
}

/// `action` with how the open text file is shown and what is held of it, when it is too large
/// to read whole.
pub(crate) fn with_opened_long<T>(
    action: impl FnOnce(crate::workspace::TextForm, &mut crate::long::ffi::Opened) -> T,
) -> Option<T> {
    with_held_text(|form, held| match held {
        HeldText::Whole(_) => None,
        HeldText::Long(long) => Some(action(form, long)),
    })
    .flatten()
}

/// `action` with how the open text file is shown and what is held of it. A long file no longer
/// open is let go.
fn with_held_text<T>(
    action: impl FnOnce(crate::workspace::TextForm, &mut HeldText) -> T,
) -> Option<T> {
    let opened = opened_text_stamp();
    let mut kept = OPENED_TEXT.relock();
    let Some((stamp, shown)) = opened else {
        kept.take_if(|(_, read)| matches!(read, Some((_, HeldText::Long(_)))));
        return None;
    };
    let unchanged = stamp.modified.is_some() && kept.as_ref().is_some_and(|(was, _)| *was == stamp);
    if !unchanged {
        let before = kept.take().and_then(|(was, read)| {
            let is_one = was.id == stamp.id && was.path == stamp.path;
            read.filter(|_| is_one)
        });
        let read = read_opened_text(&stamp, shown, before);
        *kept = Some((stamp, read));
    }
    let (_, read) = kept.as_mut()?;
    read.as_mut().map(|(form, held)| action(*form, held))
}

/// How an open file comes to be shown as text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AsText {
    /// It is text, shown by its kind.
    ByKind,
    /// The person asked to see it as its text: it is read as source, whatever its name.
    Asked,
    /// A page too large to lay out as one: its Markdown.
    LongPage,
}

/// The version of the open file, and how it comes to be shown as text; `None` when no file is
/// open that is.
fn opened_text_stamp() -> Option<(TextStamp, AsText)> {
    let (id, title, path, shown) = opened_text_file()?;
    // A file that cannot be looked at cannot be read either (`workspace::read_file`).
    let stat = std::fs::metadata(&path).ok()?;
    let stamp = TextStamp {
        id,
        title,
        path,
        bytes: stat.len(),
        modified: stat.modified().ok(),
    };
    Some((stamp, shown))
}

/// The open file's id, name and path when it is shown as text.
fn opened_text_file() -> Option<(String, String, PathBuf, AsText)> {
    let Some((id, title, path)) = opened_file() else {
        return opened_long_page();
    };
    if SHOWN_AS_TEXT.relock().contains(&id) {
        return Some((id, title, path, AsText::Asked));
    }
    // A picture, a sound or a film is otherwise never read as text.
    let pictured = with_columns(|columns| {
        columns.opened().is_some_and(|opened| {
            matches!(
                opened.kind,
                EntryKind::Image | EntryKind::Audio | EntryKind::Video
            )
        })
    });
    // Nor is a file drawn as pages (a PDF, a document), however plain its bytes.
    if pictured == Some(true) || crate::deck::Kind::of_name(&title).is_some() {
        return None;
    }
    Some((id, title, path, AsText::ByKind))
}

/// The open page when it is too large to lay out as one (`PAGE_MAX_BYTES`): its id, name and
/// path.
fn opened_long_page() -> Option<(String, String, PathBuf, AsText)> {
    let (id, title, path) = with_columns(|columns| {
        let opened = columns.opened()?.clone();
        if opened.kind != EntryKind::Page {
            return None;
        }
        let path = columns.workspace().path_of(&opened.id).ok()?;
        Some((opened.id, opened.title, path))
    })
    .flatten()?;
    let length = std::fs::metadata(&path).ok()?.len();
    (length > PAGE_MAX_BYTES).then_some((id, title, path, AsText::LongPage))
}

/// The open text file read as its text. `before` is what was held of it before it changed.
fn read_opened_text(
    stamp: &TextStamp,
    shown: AsText,
    before: Option<(crate::workspace::TextForm, HeldText)>,
) -> Option<(crate::workspace::TextForm, HeldText)> {
    use crate::workspace::{text_form, TextForm};
    let (form, whole) = match shown {
        AsText::ByKind => (
            text_form(&stamp.title),
            crate::workspace::read_text_file(&stamp.path),
        ),
        AsText::Asked => (TextForm::Source, source_text(&stamp.path)),
        AsText::LongPage => (TextForm::Prose, None),
    };
    if let Some(text) = whole {
        return Some((form, HeldText::Whole(text)));
    }
    let is_long = match shown {
        AsText::ByKind => {
            crate::workspace::read_file(&stamp.path) == crate::workspace::FileRead::Long
        }
        AsText::Asked | AsText::LongPage => crate::workspace::is_long_text(&stamp.path),
    };
    if !is_long {
        return None;
    }
    let before = before.and_then(|(was, held)| match held {
        HeldText::Long(long) if was == form => Some(long),
        HeldText::Long(_) | HeldText::Whole(_) => None,
    });
    match crate::long::ffi::Opened::read(&stamp.path, form, before) {
        Ok(long) => Some((form, HeldText::Long(long))),
        Err(error) => {
            eprintln!("a long file was not opened: {error}");
            None
        }
    }
}

/// Runs an edit on the open page and, when it changed anything, writes the page to its file
/// (`write_page_file`), unless someone else changed the file meanwhile: the edit then waits in
/// the page until it follows its file.
pub(crate) fn edit_page<T>(edit: impl FnOnce(&mut crate::page::Page) -> (bool, T)) -> Option<T> {
    let app = app();
    let (changed, result, text, id) = {
        let mut page = app.page.relock();
        let page = page.as_mut()?;
        // A page with no file of its own (a plain-text file read as a page) takes no edit.
        let id = app.page_file.relock().as_ref()?.0.clone();
        // Every change is an undo step; a call that changed nothing leaves none.
        let mut history = app.page_history.relock();
        history.record(page);
        let (changed, result) = edit(page);
        if !changed {
            history.forget_last();
        }
        (changed, result, page.to_file(), id)
    };
    if changed {
        write_page_file(&id, text);
    }
    Some(result)
}

fn utf16_of(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Where the caret goes for a press on the line being typed in that lands on the character at
/// `offset`: after the image it lands on, or -1 when it lands on no image.
///
/// # Safety
/// `text` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_inline_press(text: *const c_char, offset: usize) -> i64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let raw = utf16_of(&unsafe { text_of(text) });
    crate::page::inline_edit::press_on_image(&raw, offset).map_or(-1, |caret| caret as i64)
}

/// What the image whose `![` is at `start` in a line of the open page shows while the line is
/// typed in, as the page shows it at rest (`page::layout`). `kind` is 0 for a picture (returns
/// the file's id; `nr_page_picture_size` sizes it), 1 for a video or sound (returns its alt
/// text, set in the line's own type), 2 for no such media file (returns its alt text, or its
/// address when it has none, set small and quiet).
///
/// # Safety
/// `text` must point to a NUL-terminated string; `kind` to a writable `NrImageShows`.
#[no_mangle]
pub unsafe extern "C" fn nr_inline_image(
    text: *const c_char,
    start: usize,
    kind: *mut NrImageShows,
) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let raw = utf16_of(&unsafe { text_of(text) });
    let image = crate::page::inline_edit::image_spans(&raw)
        .into_iter()
        .find(|&(from, _)| from == start)
        .and_then(|(from, until)| {
            crate::page::inline::parse(&String::from_utf16_lossy(&raw[from..until]))
                .into_iter()
                .find_map(|segment| segment.image)
        });
    let shows = image.map_or(
        crate::page::media::ImageShows::Missing(String::new()),
        |image| open_page_image_shows(&image),
    );
    // SAFETY: the caller passes a writable u32.
    unsafe { lend_image_shows(shows, kind) }
}

// MARK: The page's editor (`page::editor`)

/// The open page as the editor reads and changes it: every change an undo step, saved.
struct OpenPage;

impl crate::page::editor::Pages for OpenPage {
    fn read<T>(&self, read: impl FnOnce(&crate::page::Page) -> T) -> Option<T> {
        app().page.relock().as_ref().map(read)
    }

    fn edit<T>(&mut self, edit: impl FnOnce(&mut crate::page::Page) -> (bool, T)) -> Option<T> {
        edit_page(edit)
    }

    fn rename(&mut self, title: &str) -> bool {
        set_page_title(title)
    }

    fn undo(&mut self, redo: bool) -> bool {
        undo_page(redo)
    }

    fn join_next(&mut self) {
        app().page_history.relock().join_next();
    }

    fn read_only(&self) -> bool {
        page_read_only()
    }

    fn follow_file(&mut self) -> Option<Vec<Option<usize>>> {
        follow_page_file()
    }

    fn file_changed(&self) -> bool {
        page_file_changed()
    }
}

static PAGE_EDITOR: std::sync::Mutex<crate::page::editor::Editor> =
    std::sync::Mutex::new(crate::page::editor::Editor::new());

fn with_page_editor<T>(
    run: impl FnOnce(&mut crate::page::editor::Editor, &mut OpenPage) -> T,
) -> T {
    let mut editor = PAGE_EDITOR.relock();
    run(&mut editor, &mut OpenPage)
}

/// A field as the boundary numbers it: 0 none, 1 the title, 2 a block's words, 3 a table's
/// cell (`row`, `column`), 4 a media block's caption.
pub fn field_of(
    kind: u32,
    block: i64,
    row: i64,
    column: i64,
) -> Option<crate::page::editor::Field> {
    use crate::page::editor::Field;
    let at = |value: i64| usize::try_from(value).ok();
    match kind {
        1 => Some(Field::Title),
        2 => Some(Field::Block(at(block)?)),
        3 => Some(Field::Cell {
            block: at(block)?,
            row: at(row)?,
            column: at(column)?,
        }),
        4 => Some(Field::Caption(at(block)?)),
        _ => None,
    }
}

/// The editor as the shell draws it.
#[repr(C)]
pub struct NrPageEditor {
    /// The blocks selected whole, -1 for none.
    pub chosen_first: i64,
    pub chosen_last: i64,
    /// The media block that has the keys (-1 none), and whether it shows its ring.
    pub media: i64,
    pub media_ring: bool,
    /// The block whose gutter shows (-1 none), and the button under the pointer: 0 none,
    /// 1 the `+`, 2 the handle.
    pub hovered: i64,
    pub button: u32,
    /// Where dragged blocks would land (-1 nowhere): before the block, or after it.
    pub drop_block: i64,
    pub drop_after: bool,
    /// What is typed in, numbered as `field_of` numbers it; `block` is -1 for the title, and
    /// `row` and `column` -1 but in a cell.
    pub field: u32,
    pub block: i64,
    pub row: i64,
    pub column: i64,
    /// The field holds a block's formatted words (`inline_style` shows them).
    pub formatted: bool,
}

/// The editor as it stands.
#[no_mangle]
pub extern "C" fn nr_page_editor() -> NrPageEditor {
    use crate::page::editor::{Button, Field};
    with_page_editor(|editor, pages| {
        let index = |value: Option<usize>| value.map_or(-1, |value| value as i64);
        let chosen = editor.chosen_range();
        let (field, block, row, column) = match editor.editing {
            None => (0, -1, -1, -1),
            Some(Field::Title) => (1, -1, -1, -1),
            Some(Field::Block(block)) => (2, block as i64, -1, -1),
            Some(Field::Cell { block, row, column }) => {
                (3, block as i64, row as i64, column as i64)
            }
            Some(Field::Caption(block)) => (4, block as i64, -1, -1),
        };
        NrPageEditor {
            chosen_first: index(chosen.map(|(first, _, _)| first)),
            chosen_last: index(chosen.map(|(_, last, _)| last)),
            media: index(editor.media.map(|(block, _)| block)),
            media_ring: editor.media.is_some_and(|(_, ring)| ring),
            hovered: index(editor.hovered),
            button: match editor.button {
                Button::None => 0,
                Button::Plus => 1,
                Button::Handle => 2,
            },
            drop_block: index(editor.drop.map(|(block, _)| block)),
            drop_after: editor.drop.is_some_and(|(_, after)| after),
            field,
            block,
            row,
            column,
            formatted: editor.formatted(pages),
        }
    })
}

/// A new page view: nothing typed in, selected or pointed at.
#[no_mangle]
pub extern "C" fn nr_page_editor_reset() {
    with_page_editor(|editor, _| *editor = crate::page::editor::Editor::new());
}

/// What is under a press, from the core's hit test of the page as laid out (`nr_page_hit`),
/// its slot named as a field: -1 is none for every block; `button` 0 none, 1 the `+`, 2 the
/// handle of block `row`; `slot` the slot of words there, numbered as `NrPageEditor.field`;
/// `below` the press is below the page's last words.
#[repr(C)]
pub struct NrPagePress {
    pub row: i64,
    pub button: u32,
    pub block: i64,
    pub media: i64,
    pub todo: i64,
    pub slot: u32,
    pub slot_block: i64,
    pub slot_row: i64,
    pub slot_column: i64,
    pub below: bool,
}

fn button_of(button: u32) -> crate::page::editor::Button {
    use crate::page::editor::Button;
    match button {
        1 => Button::Plus,
        2 => Button::Handle,
        _ => Button::None,
    }
}

/// A press on the page (`page::editor::Editor::press`), ⇧ held or not, with the field as the
/// shell holds it.
///
/// # Safety
/// `text` must point to a NUL-terminated string.
pub fn page_press(
    hit: NrPagePress,
    shift: bool,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    let at = |value: i64| usize::try_from(value).ok();
    let hit = crate::page::editor::Hit {
        row: at(hit.row),
        button: button_of(hit.button),
        block: at(hit.block),
        media: at(hit.media),
        todo: at(hit.todo),
        slot: field_of(hit.slot, hit.slot_block, hit.slot_row, hit.slot_column),
        below: hit.below,
    };
    with_page_editor(|editor, pages| editor.press(pages, hit, shift, typing))
}

/// The address a press at (`x`, `y`) of the open page, as `view` last laid it out, opens: that
/// of a link there. In the block being typed in a press places the caret, so a link there is
/// opened only by a press that `always` opens one, which is one with ⌘ held.
pub fn page_link_pressed(view: usize, x: f64, y: f64, always: bool) -> Option<String> {
    let (block, address) = crate::board::ffi::page_link_at(view, x, y)?;
    let typed_in = with_page_editor(|editor, _| {
        editor.editing.and_then(crate::page::editor::Field::block) == Some(block)
    });
    (always || !typed_in).then_some(address)
}

/// The pointer is over block `row`'s row (-1 none) and gutter `button`. Returns whether what
/// shows changed.
#[no_mangle]
pub extern "C" fn nr_page_hover(row: i64, button: u32) -> bool {
    with_page_editor(|editor, pages| {
        editor.hover(pages, usize::try_from(row).ok(), button_of(button))
    })
}

/// A handle's press has travelled (`dx`, `dy`) points on a screen of `scale` pixels a point,
/// the pointer at `y` of the page as `view` last laid it out (`board::ffi::page_drop_at` says
/// where the blocks dragged would land). `taken`: it is a drag.
pub fn page_handle_move(
    view: usize,
    y: f64,
    dx: f64,
    dy: f64,
    scale: f64,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    let drop_at = |first: usize, last: usize| crate::board::ffi::page_drop_at(view, y, first, last);
    with_page_editor(|editor, pages| editor.handle_move(pages, dx, dy, scale, drop_at, typing))
}

/// A drag has gone from one place in the page's words to another
/// (`page::editor::Editor::select`). `taken`: the page selects the words between, so the field
/// does not.
pub fn page_select(
    from: crate::page::words::Place,
    to: crate::page::words::Place,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.select(pages, from, to, typing))
}

/// The words selected across the page's fields, if any.
pub fn page_words() -> Option<crate::page::words::Words> {
    with_page_editor(|editor, _| editor.words)
}

/// `text` goes over the words selected across the page's fields. `taken`: some were.
pub fn page_type_over_words(text: &str) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.type_over_words(pages, text))
}

/// Whether the page has something selected that the Edit menu acts on: words across its fields,
/// or whole blocks.
pub fn page_selects() -> bool {
    with_page_editor(|editor, _| editor.words.is_some() || editor.chosen.is_some())
}

/// What the Edit menu asks of what is selected across the page's fields (`page_selects`).
pub fn page_words_key(asked: crate::page::keys::WordsKey) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.words_command(pages, asked))
}

/// A field of the open page as a shell lays its words out to select in them.
pub struct PageFieldWords {
    pub text: String,
    /// They are a block's formatted words (`inline_style` shows them).
    pub formatted: bool,
    /// What is selected of them by a selection across fields (`page_words`), in UTF-16 offsets.
    pub selected: Option<std::ops::Range<usize>>,
}

/// The words of `field` of the open page, as the page last kept them.
pub fn page_field_words(field: crate::page::editor::Field) -> Option<PageFieldWords> {
    let words = page_words();
    let page = app().page.relock();
    let page = page.as_ref()?;
    let text = crate::page::editor::field_text(page, field);
    Some(PageFieldWords {
        formatted: crate::page::words::is_formatted(page, field),
        selected: words.and_then(|words| words.within(page, field, &text)),
        text,
    })
}

/// A handle's press ends, ⇧ held or not. `taken`: it was a drag.
pub fn page_handle_up(
    shift: bool,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.handle_up(pages, shift, typing))
}

/// A key the page has while no field is typed in (`page::keys::Key::from_press`).
pub fn page_key(press: NrKeyPress) -> crate::page::editor::Answer {
    use crate::page::keys::{held as held_of, Key};
    with_page_editor(|editor, pages| editor.key(pages, Key::from_press(press), held_of(press.held)))
}

/// A shortcut while the page has the keys, before the menu bar. `taken`: the page took it.
pub fn page_shortcut(press: NrKeyPress) -> crate::page::editor::Answer {
    use crate::page::keys::{held as held_of, Key};
    with_page_editor(|editor, pages| {
        editor.shortcut(pages, Key::from_press(press), held_of(press.held))
    })
}

/// A shortcut while a field has the keys. `taken`: the page took it.
pub fn page_field_shortcut(
    press: NrKeyPress,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    use crate::page::keys::{held as held_of, Key};
    with_page_editor(|editor, pages| {
        editor.field_shortcut(pages, Key::from_press(press), held_of(press.held), typing)
    })
}

/// A command of the field's text view, named as the key that asks for it
/// (`page::keys::Command::from_press`). `taken`: the page took it, and the field does nothing
/// more with it.
pub fn page_text_command(
    command: NrKeyPress,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| {
        editor.command(
            pages,
            crate::page::keys::Command::from_press(command),
            typing,
        )
    })
}

/// The field moved its caret a line up (`up`) or down from `from`, as `Effect::Vertical` asked,
/// and holds the selection `start..end` now. `taken`: the caret moved.
pub fn page_vertical(
    from: usize,
    up: bool,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, _| editor.vertical(from, up, typing))
}

/// `replacement` is about to go over `start..end` of the field, held as `typing`; `marked`: an
/// input method is composing. `taken`: the page made the change itself, and the field does
/// not.
pub fn page_typed(
    start: usize,
    end: usize,
    replacement: &str,
    marked: bool,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.typed(pages, start, end, replacement, marked, typing))
}

/// The field open in the page, if any.
pub(crate) fn page_open_field() -> Option<crate::page::editor::Field> {
    with_page_editor(|editor, _| editor.editing)
}

/// The field's text changed by itself.
pub fn page_changed(typing: &crate::page::editor::Typing) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.changed(pages, typing))
}

/// The field's selection changed.
pub fn page_selection(typing: &crate::page::editor::Typing) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.selection(pages, typing))
}

/// Typing ends (the field let go of the keys), keeping what was typed.
pub fn page_end_typing(typing: &crate::page::editor::Typing) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.end_typing(pages, typing))
}

/// What the field holds is saved and it stays open (`Editor::save_typing`): typing paused.
pub fn page_save_typing(typing: &crate::page::editor::Typing) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.save_typing(pages, typing))
}

/// The page's view is going away or the app quits while the field holds `typing`
/// (`Editor::leave`).
pub fn page_leave(typing: &crate::page::editor::Typing) {
    with_page_editor(|editor, pages| editor.leave(pages, typing));
}

/// Typing starts in the title of the page just made (`Editor::name`).
pub fn page_name() -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.name(pages))
}

/// Something in the drive changed while the field holds `typing` (`Editor::file_changed`):
/// `taken` when it was the page's own file, which the page then followed.
pub fn page_file_changed_under(
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.file_changed(pages, typing))
}

/// The `/` menu while it is open: the block it hangs under and its layout
/// (`menus::slash::Layout`). `None` while it is closed.
pub fn page_slash() -> Option<(usize, crate::menus::slash::Layout)> {
    let language = interface_language();
    with_page_editor(|editor, _| {
        let slash = editor.slash.as_ref()?;
        let entries: Vec<crate::menus::slash::Entry> = slash
            .shown
            .iter()
            .map(|&command| {
                let entry = &crate::page::edit::COMMANDS[command];
                crate::menus::slash::Entry {
                    label: crate::strings::text(language, entry.label),
                    shortcut: entry.shortcut,
                    icon: entry.icon,
                    command,
                }
            })
            .collect();
        let layout = crate::menus::slash::layout(
            crate::page::edit::commands_heading(language),
            &entries,
            slash.lit,
            slash.offset,
            &mut crate::text::typeset::width,
        );
        Some((slash.block, layout))
    })
}

/// The wheel moved over the `/` menu (`nr_page_slash_scroll`).
pub(crate) fn scroll_page_slash(delta: f64, unit: u32) {
    with_page_editor(|editor, _| editor.scroll_slash(delta, unit));
}

/// The pointer is over `/` menu entry `lit`.
#[no_mangle]
pub extern "C" fn nr_page_slash_light(lit: usize) {
    with_page_editor(|editor, _| editor.light_slash(lit));
}

/// `/` menu entry `command` was chosen with the pointer.
pub fn page_slash_choose(
    command: usize,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.choose_slash(pages, command, typing))
}

/// The clipboard's text, pasted after the selected blocks or over the selected words
/// (`Effect::Paste`).
pub fn page_paste_blocks(markdown: &str) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.paste_blocks(pages, markdown))
}

/// A right click on cell `row`, `column` of table `block`: typing ends, and the cell's menu
/// (`menu_page_table`) is about that cell.
pub fn page_table_menu_open(
    block: usize,
    row: usize,
    column: usize,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.open_table_menu(pages, block, row, column, typing))
}

/// The open page's block `block` for its menu (`menus::page_block_menu`).
pub(crate) fn page_block_kind(block: usize) -> Option<crate::page::BlockKind> {
    app()
        .page
        .relock()
        .as_ref()?
        .blocks
        .get(block)
        .map(|found| found.kind.clone())
}

/// How many columns table `block` of the open page has.
pub(crate) fn page_table_columns(block: usize) -> usize {
    match page_block_kind(block) {
        Some(crate::page::BlockKind::Table { rows, .. }) => rows.first().map_or(0, Vec::len),
        _ => 0,
    }
}

/// What choosing an entry of a page's menu left for the shell (`page_menu_answer`).
static PAGE_MENU_ANSWER: std::sync::Mutex<Option<crate::page::editor::Answer>> =
    std::sync::Mutex::new(None);

/// An entry of the block menu or the table cell menu was chosen (`menus::ffi::nr_menu_run`).
fn run_page_menu(
    run: impl FnOnce(&mut crate::page::editor::Editor, &mut OpenPage) -> crate::page::editor::Answer,
) {
    let answer = with_page_editor(run);
    *PAGE_MENU_ANSWER.relock() = Some(answer);
}

pub(crate) fn run_page_block_menu(command: crate::menus::PageBlockCommand) {
    run_page_menu(|editor, pages| editor.block_menu(pages, command));
}

pub(crate) fn run_page_table_menu(command: crate::menus::PageTableCommand) {
    run_page_menu(|editor, pages| editor.table_menu(pages, command));
}

/// What the page's menu entry last chosen left for the shell, as `page_press` answers; nothing
/// taken and nothing to do when none was chosen.
pub fn page_menu_answer() -> crate::page::editor::Answer {
    PAGE_MENU_ANSWER.relock().take().unwrap_or_default()
}

/// For a check: opens the menu of block `row`, or presses its `+` (`plus`).
pub fn page_gutter(
    row: usize,
    plus: bool,
    typing: &crate::page::editor::Typing,
) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.gutter(pages, row, plus, typing))
}

/// For a check: media block `row`'s keys and caption field (`Editor::debug_media`).
pub fn page_debug_media(row: usize, step: &str) -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.debug_media(pages, row, step))
}

/// For a check: typing starts at the end of the first block.
pub fn page_edit_first() -> crate::page::editor::Answer {
    with_page_editor(|editor, pages| editor.edit_first(pages))
}

/// Whether this run traces the line typed in (`NR_PAGE_TRACE`, `launch::Launch::trace_page`).
#[no_mangle]
pub extern "C" fn nr_page_tracing() -> bool {
    crate::launch::get().trace_page
}

/// How a block's raw `text` shows while it is typed in, in type of `size` and `weight` on a
/// line `width` wide with the selection `start..end` in UTF-16 offsets
/// (`page::inline_edit::style`): its spans, each a stretch of UTF-16 offsets with how it shows,
/// and its images, each from its `!` to its `)`.
pub fn inline_style(
    text: &str,
    start: usize,
    end: usize,
    size: f64,
    weight: f64,
    width: f64,
) -> crate::page::inline_edit::Style {
    crate::page::inline_edit::style(&utf16_of(text), (start, end), size, weight, width)
}

/// Steps the open page back one change, or forward again, and saves it. Returns whether
/// there was a step to take.
fn undo_page(redo: bool) -> bool {
    let app = app();
    let (text, id) = {
        let mut page = app.page.relock();
        let Some(page) = page.as_mut() else {
            return false;
        };
        let mut history = app.page_history.relock();
        let stepped = if redo {
            history.redo(page)
        } else {
            history.undo(page)
        };
        if !stepped {
            return false;
        }
        let Some(id) = app.page_file.relock().as_ref().map(|file| file.0.clone()) else {
            return false;
        };
        (page.to_file(), id)
    };
    write_page_file(&id, text);
    true
}

/// Gives the open page a new title. A page whose file states its title keeps the file's
/// name; any other page is its file's name, so the file is renamed, and the page is titled by
/// the name it got. Returns false when the drive refused the new name, which a notice explains:
/// the page may be going away, and then no view waits for the answer.
fn set_page_title(title: &str) -> bool {
    let title = title.trim().to_owned();
    if title.is_empty() {
        return true;
    }
    let stated = app().page.relock().as_ref().map(|page| page.states_title);
    match stated {
        Some(true) => {
            edit_page(|page| {
                let changed = page.title != title;
                page.title.clone_from(&title);
                (changed, ())
            });
            true
        }
        Some(false) => {
            let Some(id) = app().page_file.relock().as_ref().map(|file| file.0.clone()) else {
                return true;
            };
            let renamed = with_columns(|columns| columns.rename_id(&id, &title)).unwrap_or(Ok(()));
            watch_open_columns();
            if let Err(why) = renamed {
                let language = interface_language();
                crate::menus::ffi::leave_notice(
                    crate::menus::update_failed(language),
                    why.say(language),
                );
                return false;
            }
            if let Some((_, name)) = page_file_now(&id) {
                follow_page_name(&name);
            }
            true
        }
        None => true,
    }
}

/// What an image of the open page shows, beside the page's file.
pub(crate) fn open_page_image_shows(
    image: &crate::page::inline::Image,
) -> crate::page::media::ImageShows {
    use crate::page::media::ImageShows;
    let missing = || {
        ImageShows::Missing(if image.alt.is_empty() {
            image.src.clone()
        } else {
            image.alt.clone()
        })
    };
    let Some(id) = app().page_file.relock().as_ref().map(|file| file.0.clone()) else {
        return missing();
    };
    with_columns(|columns| {
        let workspace = columns.workspace();
        let path = workspace.path_of(&id).ok()?;
        Some(crate::page::media::image_shows(workspace, &path, image))
    })
    .flatten()
    .unwrap_or_else(missing)
}

/// What an image written in a page shows (`page::media::ImageShows`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrImageShows {
    /// The picture whose id is lent.
    Picture,
    /// Its words, lent.
    Words,
    /// The words that say it is missing, lent.
    Missing,
}

/// Writes what an image shows as `kind` and lends its id or words.
///
/// # Safety
/// `kind` must point to a writable `NrImageShows`.
unsafe fn lend_image_shows(
    shows: crate::page::media::ImageShows,
    kind: *mut NrImageShows,
) -> NrText {
    use crate::page::media::ImageShows;
    let (code, text) = match shows {
        ImageShows::Picture { id, .. } => (NrImageShows::Picture, id),
        ImageShows::Words(words) => (NrImageShows::Words, words),
        ImageShows::Missing(words) => (NrImageShows::Missing, words),
    };
    // SAFETY: the caller passes a writable value.
    unsafe { kind.write(code) };
    lend(text)
}

/// What player block `index` of the open page shows and plays (`page::media::player_shows`),
/// and of the file it plays its stored size and length; with the block's id. `None` for a
/// block that is no player.
fn page_player_shown(index: usize) -> Option<(String, crate::page::players::Shown)> {
    let (block, html) = {
        let page = app().page.relock();
        let page = page.as_ref()?;
        (
            page.blocks.get(index)?.id.clone(),
            page.player_html(index)?.to_owned(),
        )
    };
    let page_id = app().page_file.relock().as_ref().map(|file| file.0.clone());
    let tag = crate::page::media::player_tag(&html)?;
    // A page with no file of its own plays nothing: it has no folder to name files from.
    let (shows, played) = with_columns(|columns| {
        let workspace = columns.workspace();
        let page_path = page_id
            .as_ref()
            .and_then(|id| workspace.path_of(id).ok())
            .unwrap_or_default();
        let shows = crate::page::media::player_shows(workspace, &page_path, &tag);
        let played = shows
            .plays
            .as_ref()
            .and_then(|(_, file)| workspace.path_of(file).ok());
        (shows, played)
    })?;
    let probed = played
        .map(|path| crate::media::probe_once(&path))
        .unwrap_or_default();
    let (media_width, media_height) = probed.dimensions.unwrap_or((0, 0));
    let shown = crate::page::players::Shown {
        shows,
        media_width: f64::from(media_width),
        media_height: f64::from(media_height),
        duration: probed
            .duration_seconds
            .filter(|seconds| seconds.is_finite())
            .unwrap_or(0.0),
    };
    Some((block, shown))
}

fn page_players() -> std::sync::MutexGuard<'static, crate::page::players::PagePlayers> {
    app().page_players.relock()
}

/// The texts `nr_page_player_lay` hands out: the block's id, its words, its file's id and its
/// poster's.
static PAGE_PLAYER_LENT: std::sync::Mutex<[String; 4]> =
    std::sync::Mutex::new([String::new(), String::new(), String::new(), String::new()]);

/// What a page's player block shows (`page::players::Kind`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrPlayerKind {
    /// No player.
    None,
    /// Its words.
    Words,
    /// A picture.
    Video,
    /// A sound's pill.
    Sound,
}

/// A player block of the open page as laid out (`page::players::PagePlayers::lay`).
#[repr(C)]
pub struct NrPagePlayer {
    pub kind: NrPlayerKind,
    pub block: NrText,
    /// The element's box (its words' line), and the picture's place in it.
    pub frame: NrRect,
    pub picture: NrRect,
    /// It draws the preview's controls.
    pub controls: bool,
    /// What it shows changed, so its controls are made again. `slept`: it went from awake to
    /// rest and its file closed (the shell releases the sound output and the layer).
    pub changed: bool,
    pub slept: bool,
    pub words: NrText,
    /// The ids of its file and of its poster's picture; empty when it has none.
    pub file: NrText,
    pub poster: NrText,
}

fn nr_rect(rect: crate::preview::player::video_controls::Rect) -> NrRect {
    NrRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

/// Lays out player block `index` of the open page with its box's top at `top`, in a column
/// from `side`, `column` wide. The texts are valid until the next call of this.
#[no_mangle]
pub extern "C" fn nr_page_player_lay(
    index: usize,
    top: f64,
    side: f64,
    column: f64,
) -> NrPagePlayer {
    use crate::page::players::Kind;
    let zero = || NrRect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
    let mut lent = PAGE_PLAYER_LENT.relock();
    let Some((block, shown)) = page_player_shown(index) else {
        *lent = Default::default();
        let none = || NrText::borrowing("");
        return NrPagePlayer {
            kind: NrPlayerKind::None,
            block: none(),
            frame: zero(),
            picture: zero(),
            controls: false,
            changed: false,
            slept: false,
            words: none(),
            file: none(),
            poster: none(),
        };
    };
    *lent = [
        block.clone(),
        shown.shows.words.clone(),
        // Lent as empty text when it plays nothing.
        shown
            .shows
            .plays
            .as_ref()
            .map_or_else(String::new, |(_, file)| file.clone()),
        shown.shows.poster.clone(),
    ];
    let laid = page_players().lay(index, &block, shown, top, side, column);
    if laid.slept {
        close_page_preview();
    }
    NrPagePlayer {
        kind: match laid.kind {
            Kind::Words => NrPlayerKind::Words,
            Kind::Video => NrPlayerKind::Video,
            Kind::Sound => NrPlayerKind::Sound,
        },
        block: NrText::borrowing(&lent[0]),
        frame: nr_rect(laid.frame),
        picture: nr_rect(laid.picture),
        controls: laid.controls,
        changed: laid.changed,
        slept: laid.slept,
        words: NrText::borrowing(&lent[1]),
        file: NrText::borrowing(&lent[2]),
        poster: NrText::borrowing(&lent[3]),
    }
}

/// The page's layout is done: the players of blocks not laid out (`seen`, ids one per line)
/// are let go, the one awake put to rest and its file closed. Returns the blocks let go, one per
/// line. Valid until the next call that lends text.
///
/// # Safety
/// `seen` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_page_players_forget(seen: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let seen = ids_of(&unsafe { text_of(seen) });
    let (awake, gone) = {
        let mut players = page_players();
        let awake = players.awake().map(str::to_owned);
        (awake, players.forget_except(&seen))
    };
    if awake.is_some_and(|block| gone.contains(&block)) {
        close_page_preview();
    }
    lend(gone.join("\n"))
}

/// The block whose player is awake; empty when none is. Valid until the next call that lends
/// text.
#[no_mangle]
pub extern "C" fn nr_page_player_awake() -> NrText {
    lend(page_players().awake().unwrap_or_default().to_owned())
}

/// What waking a page's player opened.
#[repr(C)]
pub struct NrPlayerWake {
    /// Its file is the preview's now, paused where it was left.
    pub opened: bool,
    /// A picture, which the shell gives a layer where the picture sits; else a sound.
    pub video: bool,
}

/// Wakes `block`'s player: its file opens in the preview, in place of whatever it held, where it
/// was left, muted when the element says. The one awake before must be put to rest first
/// (`nr_page_player_sleep`). Nothing opens when it plays nothing or its file has gone.
///
/// # Safety
/// `block` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_page_player_wake(block: *const c_char) -> NrPlayerWake {
    // SAFETY: the caller passes a NUL-terminated string.
    let block = unsafe { text_of(block) };
    let file = page_players().file_of(&block).map(str::to_owned);
    let path = file
        .and_then(|file| with_columns(|columns| columns.workspace().path_of(&file).ok()).flatten());
    let Some((waking, path)) = page_players().wake(&block, path.is_some()).zip(path) else {
        return NrPlayerWake {
            opened: false,
            video: false,
        };
    };
    let what = if waking.video {
        crate::preview::Playing::Video
    } else {
        crate::preview::Playing::Sound
    };
    let number = hold_preview(|| {
        let preview = Preview::start_as(path.to_string_lossy().into_owned(), what, waking.start_at);
        if waking.muted {
            preview.set_muted(true);
        }
        preview
    });
    PAGE_PREVIEW.store(number, std::sync::atomic::Ordering::Relaxed);
    NrPlayerWake {
        opened: true,
        video: waking.video,
    }
}

/// Puts the page's player awake back to rest where it was, and closes its file. Returns its
/// block; empty when none was awake. Valid until the next call that lends text.
#[no_mangle]
pub extern "C" fn nr_page_player_sleep() -> NrText {
    // Another opener may have taken the preview since (a video selected in a column): the
    // player then rests at its start and what plays now is left playing.
    let ours = PAGE_PREVIEW.load(std::sync::atomic::Ordering::Relaxed)
        == PREVIEW_HELD.load(std::sync::atomic::Ordering::Relaxed);
    let info = ours
        .then(|| with_preview(Preview::info))
        .flatten()
        .unwrap_or_default();
    let slept = page_players().sleep(info.position_seconds, info.ended);
    if slept.is_some() {
        close_page_preview();
    }
    lend(slept.unwrap_or_default())
}

/// What a look at the page's player awake asks of the shell.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrPlayerFollow {
    /// None is awake.
    Nothing,
    /// It goes to rest: the shell calls `nr_page_player_sleep`.
    Sleep,
    /// It carries on and its controls are drawn again (a `loop` played to its end plays again).
    Draw,
}

/// A look at the page's player awake, the page `visible` in a window or not.
#[no_mangle]
pub extern "C" fn nr_page_player_follow(visible: bool) -> NrPlayerFollow {
    use crate::page::players::Follow;
    let ended = with_preview(Preview::info).is_some_and(|info| info.ended);
    let follow = page_players().follow(visible, ended);
    match follow {
        None => NrPlayerFollow::Nothing,
        Some(Follow::Sleep) => NrPlayerFollow::Sleep,
        Some(Follow::PlayAgain) => {
            with_preview(Preview::toggle_playing);
            NrPlayerFollow::Draw
        }
        Some(Follow::Draw) => NrPlayerFollow::Draw,
    }
}

/// For a check (`previewpage`): what the open page's players show and do, as one line of JSON
/// (`page::players::PagePlayers::report`). The shell says where the page's top-left corner is
/// from the window's, whether its sound output runs, the blocks selected (`chosen_start` -1:
/// none), the block being typed in (-1: none) and what has the keys. It reads and changes
/// nothing. Valid until the next call that lends text.
///
/// # Safety
/// `keys` must point to a NUL-terminated string.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn nr_page_players_report(
    corner_x: f64,
    corner_y: f64,
    output: bool,
    chosen_start: i64,
    chosen_end: i64,
    editing: i64,
    keys: *const c_char,
) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let keys = unsafe { text_of(keys) };
    let blocks = app()
        .page
        .relock()
        .as_ref()
        .map_or(-1, |page| page.blocks.len() as i64);
    let stats = with_preview(Preview::audio_stats).unwrap_or_default();
    let observed = crate::page::players::Observed {
        corner: (corner_x, corner_y),
        preview: with_preview(Preview::info),
        menu: with_preview(Preview::menu).unwrap_or_default(),
        sound_frames: stats.frames,
        sound_peak: stats.peak,
        output,
        chosen: (chosen_start >= 0).then_some((chosen_start, chosen_end)),
        editing,
        keys,
        blocks,
    };
    lend(page_players().report(&observed))
}

/// Goes up each time the theme's colours change, so the shell's cache of them follows
/// (`nr_theme_revision`).
static THEME_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times the theme's colours have changed: a shell drops the colours it keeps when
/// this differs from the count it kept them at.
#[no_mangle]
pub extern "C" fn nr_theme_revision() -> u64 {
    THEME_REVISION.load(std::sync::atomic::Ordering::Acquire)
}

/// Derives the theme in effect from the appearance choices and bumps the revision views
/// redraw on. Running terminals take its colours too.
pub(crate) fn apply_appearance() {
    let theme = {
        let mut appearance = app().appearance.relock();
        if appearance.0.follows_the_day() && appearance.0.sky().is_none() {
            // It was left to the sun just now, or the app just opened.
            appearance.0.look_up(sky_now(), Rest::Resting);
        }
        let mode = appearance.0.mode(appearance.1);
        let settings = &mut appearance.0;
        settings.showing_dark = mode == Mode::Dark;
        let chosen = settings.folder_skin();
        crate::skin::show(chosen.as_ref(), mode, settings.sky());
        crate::skin::fonts::show(chosen.as_ref(), [&settings.font, &settings.code_font]);
        crate::skin::glass::show(settings.glass());
        let mut look = settings.theme_of(mode).appearance();
        look.picture = settings.backdrop(mode);
        derive(&look, mode).map(|theme| theme.over_materials(&settings.materials(mode)))
    };
    if let Some(theme) = theme {
        *app().theme.relock() = theme;
        THEME_REVISION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let palette = terminal_palette();
        let sessions = app().sessions.relock();
        for session in sessions.values() {
            session.set_palette(palette);
        }
    }
}

pub(crate) fn with_appearance<T>(
    action: impl FnOnce(&mut crate::settings::appearance::Settings) -> T,
) -> T {
    let mut appearance = app().appearance.relock();
    action(&mut appearance.0)
}

/// The person changes the appearance choices, as `action` says (`keep_appearance`): from now on
/// this is the look their other computers follow.
pub(crate) fn change_appearance(
    action: impl FnOnce(&mut crate::settings::appearance::Settings) -> bool,
) -> bool {
    let changed = keep_appearance(|settings| {
        let changed = action(settings);
        if changed {
            settings.touch();
        }
        changed
    });
    if changed {
        crate::remote::app::look_changed();
    }
    changed
}

/// A person who is new here picks a theme in the first run, as `action` says. The look gets no age
/// by it: linked to a computer they have made their own, this one follows that, not it this one.
pub(crate) fn first_appearance(
    action: impl FnOnce(&mut crate::settings::appearance::Settings) -> bool,
) -> bool {
    keep_appearance(action)
}

/// The person changed the look at `changed` on another of their computers, to `appearance`
/// (`Settings::follow`).
pub(crate) fn follow_appearance(
    changed: u64,
    appearance: serde_json::Map<String, serde_json::Value>,
) {
    if keep_appearance(|settings| settings.follow(changed, appearance)) {
        crate::remote::app::look_changed();
        crate::notify_changed();
    }
}

/// Changes the appearance choices; when `action` says they changed, keeps them and applies
/// the theme they give. Returns whether they changed.
fn keep_appearance(
    action: impl FnOnce(&mut crate::settings::appearance::Settings) -> bool,
) -> bool {
    let (changed, follows_anew, used) = with_appearance(|settings| {
        let follows = |settings: &crate::settings::appearance::Settings| {
            (settings.rotate, settings.follows_the_day())
        };
        let before = follows(settings);
        let used = settings.used.clone();
        let changed = action(settings);
        if changed {
            if let Err(error) = settings.save() {
                eprintln!("the appearance was not kept: {error}");
            }
            remember_look(settings.since);
        }
        let used = (settings.used != used).then(|| settings.used.join("\n"));
        (changed, follows(settings) != before, used)
    });
    if let Some(used) = used {
        let support = crate::paths::get().support;
        let kept = std::fs::create_dir_all(&support)
            .and_then(|()| std::fs::write(support.join(THEMES_USED), used));
        if let Err(error) = kept {
            eprintln!("the themes used were not kept: {error}");
        }
    }
    if changed {
        apply_appearance();
    }
    if follows_anew {
        look_at_the_day();
    }
    changed
}

/// The file in the app's folder (`paths::Paths::support`) that keeps when the person last changed
/// the look (`appearance::following`).
const LOOK_CHANGED: &str = "look-changed";

/// Keeps that the look in the settings file is of `since`.
fn remember_look(since: u64) {
    let paths = crate::paths::get();
    let record = paths.support.join(LOOK_CHANGED);
    let kept = std::fs::create_dir_all(&paths.support).and_then(|()| {
        crate::settings::appearance::following::remember(&paths.settings_file, &record, since)
    });
    if let Err(error) = kept {
        eprintln!("when the look was changed was not kept: {error}");
    }
}

/// The file in the app's folder (`paths::Paths::support`) that keeps the day the theme last
/// took its daily turn, as `rotation::day_at` counts days.
const THEME_DAY: &str = "theme-day";
/// The file beside it that keeps the themes the person put on, newest first, an id to a
/// line (`appearance::Settings::used`).
const THEMES_USED: &str = "themes-used";

/// Today, as the daily theme counts days. A check's day lasts as long as it says (`NR_DAY`).
fn theme_day() -> Option<i64> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    match crate::launch::get().day_seconds {
        Some(length) => Some((seconds as f64 / length) as i64),
        None => crate::settings::appearance::rotation::day_at(seconds as i64),
    }
}

/// Gives the theme its daily turn when a new day has begun (`Settings::turn`) and keeps the
/// day seen for the next launch. Whether the theme changed.
fn turn_appearance() -> bool {
    let Some(today) = theme_day() else {
        return false;
    };
    let mut seen = None;
    // Not a change of the person's: each of their computers takes the same turn by the day.
    let changed = keep_appearance(|settings| {
        let before = settings.rotated;
        let changed = settings.turn(today);
        if settings.rotated != before {
            seen = Some(settings.rotated);
        }
        changed
    });
    if let Some(day) = seen {
        if let Err(error) = keep_theme_day(day) {
            eprintln!("the theme's day was not kept: {error}");
        }
    }
    changed
}

/// Keeps `day` as the last the theme took its turn on, or nothing once no theme rotates.
fn keep_theme_day(day: Option<i64>) -> std::io::Result<()> {
    let support = crate::paths::get().support;
    let file = support.join(THEME_DAY);
    match day {
        Some(day) => {
            std::fs::create_dir_all(&support)?;
            std::fs::write(file, day.to_string())
        }
        None => match std::fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

/// The light outside (`skin::daylight`), or a check's own.
fn sky_now() -> crate::skin::daylight::Light {
    use crate::skin::daylight;
    let launch = crate::launch::get();
    if let Some(night) = launch.held_night {
        return daylight::Light::by(night);
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    match launch.day_seconds {
        Some(length) => daylight::in_a_check((seconds / length).fract()),
        None => daylight::here(seconds),
    }
}

/// Brings a theme that follows the day to where the sun is now. Whether anything changed.
fn look_at_the_sky() -> bool {
    if !with_appearance(|settings| settings.follows_the_day()) {
        return false;
    }
    let light = sky_now();
    let rest = hands_now();
    let changed = with_appearance(|settings| settings.look_up(light, rest));
    if changed {
        apply_appearance();
    }
    changed
}

static HANDS: std::sync::Mutex<Hands> = std::sync::Mutex::new(Hands::new());

/// Whether the person types, or has pressed no key for a minute.
fn hands_now() -> Rest {
    HANDS.relock().at(std::time::Instant::now(), day_look())
}

pub(crate) fn person_typed() {
    HANDS.relock().press(std::time::Instant::now());
}

/// Fetches the versions the library has of the themes that are here (`skin::library`): of the one
/// in use only while the person rests, since it changes what they look at.
pub(crate) fn bring_themes_up_to_date() {
    let behind = with_appearance(|settings| settings.themes_behind());
    let rest = hands_now();
    let mut waits = false;
    for (id, in_use) in behind {
        if in_use && rest == Rest::Typing {
            waits = true;
        } else {
            crate::skin::library::get(&id);
        }
    }
    if HANDS.relock().let_theme_wait(waits) {
        look_at_the_day();
    }
}

/// The theme `id` of the library's came, in `file` (`Settings::theme_came`): unpacked with no lock
/// held, since that takes as long as the theme is large.
pub(crate) fn theme_came(id: &str, version: u64, file: &Path) {
    let Some(skins) = with_appearance(|settings| settings.wants(id)) else {
        return;
    };
    let unpacked = crate::skin::share::unpack_listed(&skins, file, id, version);
    let taken = unpacked.and_then(|theme| {
        let mut taken = Ok(false);
        change_appearance(|settings| {
            taken = settings.theme_came(id, theme);
            matches!(taken, Ok(true))
        });
        taken
    });
    if let Err(error) = taken {
        theme_did_not_come(id, error.to_string());
    }
}

/// The theme `id` did not come. The person is told if they picked it; a new version of one they
/// have is tried again with the next list.
pub(crate) fn theme_did_not_come(id: &str, why: String) {
    if with_appearance(|settings| settings.theme_did_not_come(id)) {
        let title = crate::strings::key::APPEARANCE_NOT_FETCHED;
        let title = crate::strings::text(interface_language(), title);
        crate::menus::ffi::leave_notice(title, why);
    } else {
        eprintln!("the theme {id} was not brought up to date: {why}");
    }
}

static DAY_FOLLOWER: std::sync::OnceLock<std::thread::Thread> = std::sync::OnceLock::new();

/// How often the follower looks at the clock and the sky: once a minute, which goes by as fast in
/// a check's short day (`NR_DAY`) as its hours do.
fn day_look() -> std::time::Duration {
    const DAY: f64 = 86_400.0;
    const LOOKS: f64 = 1440.0;
    let day = crate::launch::get().day_seconds.unwrap_or(DAY);
    std::time::Duration::from_secs_f64((day / LOOKS).clamp(1.0 / 60.0, 60.0))
}

/// Follows the day for as long as the app runs: a theme that rotates takes its turn in an app
/// left open overnight, and one that follows the sun goes with it. Neither the date nor the sun
/// tells anyone it moved, and a computer asleep counts no time, so it looks once a minute and as
/// the window comes forward (`look_at_the_day`), and most looks change nothing. A new version of
/// the theme in use waits here for the person to rest. While there is none of these it sleeps
/// until there is.
fn follow_days() {
    let look = day_look();
    let follower = std::thread::Builder::new()
        .name("theme day".to_owned())
        .spawn(move || loop {
            follow_until_the_next(look);
        });
    if let Ok(follower) = follower {
        let _ = DAY_FOLLOWER.set(follower.thread().clone());
    }
}

/// Waits for `look`, or for as long as there is nothing to follow, then brings the theme to where
/// the day is.
fn follow_until_the_next(look: std::time::Duration) {
    let waits = HANDS.relock().theme_waits();
    if waits || with_appearance(|settings| settings.rotates() || settings.follows_the_day()) {
        std::thread::park_timeout(look);
    } else {
        std::thread::park();
    }
    if waits {
        bring_themes_up_to_date();
    }
    let turned = turn_appearance();
    if look_at_the_sky() || turned {
        crate::notify_changed();
    }
}

/// The person turned the daily theme on or off, left the theme to the sun, or came back to the
/// window: the follower looks at once. So the day the daily theme was turned on is the day seen,
/// and its theme stays until the next.
fn look_at_the_day() {
    if let Some(follower) = DAY_FOLLOWER.get() {
        follower.unpark();
    }
}

fn mode_of(dark: bool) -> Mode {
    if dark {
        Mode::Dark
    } else {
        Mode::Light
    }
}

/// Reads the look the person chose from the settings `file`, and what the app remembers of it.
fn open_look(file: &Path, system_is_dark: bool) {
    let support = crate::paths::get().support;
    let mut settings = crate::settings::appearance::Settings::open(file);
    settings.rotated = std::fs::read_to_string(support.join(THEME_DAY))
        .ok()
        .and_then(|day| day.trim().parse().ok());
    settings.used = std::fs::read_to_string(support.join(THEMES_USED))
        .map(|used| used.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    let record = support.join(LOOK_CHANGED);
    settings.since = crate::settings::appearance::following::changed_at(file, &record);
    *app().appearance.relock() = (settings, system_is_dark);
}

/// Reads the look for the host, which has no window (`remote::host`): what the person changes
/// meanwhile on another computer of theirs is how the app looks when it next opens here. A machine
/// the app was never used on has no settings, and keeps none.
pub(crate) fn open_look_for_host() {
    let file = crate::paths::get().settings_file;
    if crate::launch::get().theme.is_none() && file.exists() {
        open_look(&file, false);
        watch_settings_file(file);
    }
}

/// Applies the appearance at launch: the choices kept in the app's settings folder
/// (`paths::Paths::settings`), or a check's own look (`NR_THEME`), for which nothing kept is
/// read: its colours when it names them, and the look it names shown as chosen in Settings.
/// `system_is_dark` says which look the system is showing, for a person who follows it.
#[no_mangle]
pub extern "C" fn nr_appearance_start(system_is_dark: bool) {
    if let Err(why) = crate::menus::ffi::load_shortcuts(&crate::paths::get().settings_file) {
        settings_file_broken(why);
    }
    let Some(check) = &crate::launch::get().theme else {
        let file = crate::paths::get().settings_file;
        open_look(&file, system_is_dark);
        // A new day since the app last ran: it opens in the theme whose turn it is.
        if !turn_appearance() {
            apply_appearance();
        }
        watch_settings_file(file);
        follow_days();
        open_waiting_themes();
        return;
    };
    with_appearance(|settings| settings.check_choice(check.dark));
    if let Some(colours) = &check.colours {
        let appearance = Appearance {
            background: colours.background.clone(),
            foreground: colours.foreground.clone(),
            accent_color: colours.accent.clone(),
            cta_color: colours.call_to_action.clone(),
            contrast: colours.contrast,
            status: crate::theme::Status::default(),
            picture: None,
            terminal: crate::theme::TerminalColors::Xterm,
        };
        let mode = mode_of(colours.dark);
        if let Some(theme) = derive(&appearance, mode) {
            *app().theme.relock() = theme;
        }
    }
}

/// Watches the settings file's folder for as long as the app runs, so an edit by the person or
/// their agent applies at once (`settings::file`). Editors save by writing a new file and moving
/// it over the old one, which a watch of the file alone would lose.
fn watch_settings_file(file: PathBuf) {
    static WATCH: std::sync::OnceLock<std::sync::Mutex<crate::drive::watch::FolderWatch>> =
        std::sync::OnceLock::new();
    let Some(folder) = file.parent().map(Path::to_path_buf) else {
        return;
    };
    if std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    let read = file.clone();
    let Ok(mut watch) =
        crate::drive::watch::FolderWatch::start(move || settings_file_changed(&read))
    else {
        return;
    };
    watch.watch(&[folder]);
    let _ = WATCH.set(std::sync::Mutex::new(watch));
}

/// Why the settings file can't be read; empty while it can.
static SETTINGS_BROKEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// The settings file can't be read, for the reason `why`: what it set before stays in effect, and
/// whoever broke it is told where, once: its folder changes for other files too.
fn settings_file_broken(why: String) {
    if std::mem::replace(&mut *SETTINGS_BROKEN.relock(), why.clone()) == why {
        return;
    }
    crate::diagnostics::write_with(
        crate::diagnostics::Level::Warn,
        "the settings file was not applied",
        &serde_json::json!({ "why": why }),
    );
    eprintln!("the settings file was not applied: {why}");
    let title = crate::strings::text(
        interface_language(),
        crate::strings::key::SETTINGS_FILE_BROKEN,
    );
    crate::menus::ffi::leave_notice(title, why);
}

/// The settings file changed on disk: its appearance and the keys it gives the app's commands
/// apply when they differ from those in effect. A file broken by hand leaves both as they were; the
/// drive it names is read at the next start (`selection`), since changing the drive ends every
/// terminal, the agent's that wrote it among them.
fn settings_file_changed(file: &Path) {
    // Read while nothing else changes the look: what the person picks between a reading and its use
    // would count as undone by the file, and then as done again by them just now.
    let changed = with_appearance(|current| {
        let read = crate::settings::appearance::Settings::read(file)?;
        let changed = current.adopt(read);
        if changed {
            current.touch();
            remember_look(current.since);
        }
        Ok::<_, String>(changed)
    });
    let changed = match changed {
        Ok(changed) => changed,
        Err(why) => return settings_file_broken(why),
    };
    SETTINGS_BROKEN.relock().clear();
    // It was read a moment ago, so it reads.
    let keys_changed = crate::menus::ffi::load_shortcuts(file).unwrap_or(false);
    let icons_changed =
        places::with_own(|columns| columns.workspace().load_icons(file)).unwrap_or(false);
    if changed {
        apply_appearance();
        // The file may have turned the daily theme on or off, or left the theme to the sun.
        look_at_the_day();
        crate::remote::app::look_changed();
    }
    if changed || icons_changed || keys_changed {
        crate::notify_changed();
    }
}

/// Whether the theme in effect, the one every view is drawn in, is the dark one: a check's
/// own look (`NR_THEME`) as much as a person's choice.
#[no_mangle]
pub extern "C" fn nr_appearance_is_dark() -> bool {
    app().theme.relock().mode == Mode::Dark
}

/// Fills `out` with a theme colour by its token name (`background`, `foreground`, `frame`,
/// `border`, `muted-foreground`, …). Returns false for a name that is not a token.
///
/// # Safety
/// `name` must point to a NUL-terminated string and `out` to storage for one `NrColor`.
#[no_mangle]
pub unsafe extern "C" fn nr_theme_color(name: *const c_char, out: *mut NrColor) -> bool {
    // SAFETY: the caller passes a NUL-terminated string.
    let name = unsafe { text_of(name) };
    let Some(token) = crate::theme::Token::named(&name) else {
        return false;
    };
    let theme = app().theme.relock();
    let (color, alpha) = theme.token(token);
    let [red, green, blue] = oklch_to_srgb8(color);
    // SAFETY: the caller passes storage for one colour.
    unsafe {
        out.write(NrColor {
            red: f32::from(red) / 255.0,
            green: f32::from(green) / 255.0,
            blue: f32::from(blue) / 255.0,
            alpha: alpha as f32,
        });
    }
    true
}

/// The light the glass of the theme in effect holds the picture to (`Theme::glass_holds`).
pub fn glass_holds() -> [f32; 3] {
    app().theme.relock().glass_holds()
}

/// The terminal's view changed size or cell. The grid, and the process, change only when a
/// whole cell is gained or lost; the shell calls this at most once a frame.
#[no_mangle]
pub extern "C" fn nr_terminal_resize(number: u64, view: NrTerminalView) {
    with_shown(number, |terminal| terminal.resize(view.size()));
    fit_unfitted(view.size());
}

/// Sends `length` bytes to the terminal's process, as typed.
///
/// # Safety
/// `bytes` must point to `length` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_input(number: u64, bytes: *const u8, length: usize) {
    // SAFETY: the caller passes `length` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, length) };
    with_shown(number, |terminal| terminal.input(bytes));
}

/// A key pressed on the terminal. Returns whether the terminal sent it as a key; a key that
/// types (Space included) is not sent, and goes on to the input system as text.
#[no_mangle]
pub extern "C" fn nr_terminal_key(number: u64, press: NrKeyPress) -> bool {
    let Some(key) = crate::terminal::input::Key::from_press(press.key) else {
        return false;
    };
    with_shown(number, |terminal| {
        terminal.key(key, crate::terminal::input::Modifiers::held(press.held))
    });
    true
}

/// What the mouse did over the terminal.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMouseAction {
    Pressed,
    Dragged,
    Released,
}

/// A mouse button.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMouseButton {
    Left,
    Middle,
    Right,
}

/// Opens `path` in a tab of its own, as a path another program asks for
/// (`Columns::open_from_outside`): a file a session names, pressed in its terminal or in its
/// conversation. The person pressed it, so its tab is the one in use. False when it cannot be
/// opened.
pub(crate) fn open_in_tab(path: &std::path::Path) -> bool {
    let opened = with_columns(|columns| columns.open_from_outside(path, Opening::Front));
    if !matches!(opened, Some(Ok(()))) {
        return false;
    }
    watch_open_columns();
    crate::notify_changed();
    true
}

/// The mouse over the terminal, at `x`, `y` in the view's pixels from its top left. `clicks`
/// is 2 for a double click and 3 for a triple; `modifiers` the keys held (`NR_HELD_*`).
#[no_mangle]
pub extern "C" fn nr_terminal_mouse(
    number: u64,
    action: NrMouseAction,
    button: NrMouseButton,
    x: f32,
    y: f32,
    clicks: u32,
    modifiers: u32,
) {
    use crate::terminal::input::MouseAction;
    let action = match action {
        NrMouseAction::Pressed => MouseAction::Press,
        NrMouseAction::Dragged => MouseAction::Drag,
        NrMouseAction::Released => MouseAction::Release,
    };
    // xterm's numbers for the buttons.
    let button = match button {
        NrMouseButton::Left => 0,
        NrMouseButton::Middle => 1,
        NrMouseButton::Right => 2,
    };
    with_shown(number, |terminal| {
        terminal.mouse(
            action,
            button,
            x,
            y,
            clicks,
            crate::terminal::input::Modifiers::held(modifiers),
        )
    });
}

/// The wheel or trackpad over the terminal at `x`, `y`. `delta` is pixels of the view when
/// `precise` (a trackpad) and wheel notches when not; positive shows older output.
pub(crate) fn terminal_scroll(
    number: u64,
    delta: f32,
    precise: bool,
    x: f32,
    y: f32,
    modifiers: crate::terminal::input::Modifiers,
) {
    with_shown(number, |terminal| {
        terminal.scroll(delta, precise, x, y, modifiers)
    });
}

/// The terminal's selected text, empty when nothing is selected, for the pasteboard.
#[no_mangle]
pub extern "C" fn nr_terminal_copy(number: u64) -> NrText {
    lend(with_shown(number, crate::terminal::Terminal::copy).unwrap_or_default())
}

/// Selects everything in the terminal, its scrollback included.
#[no_mangle]
pub extern "C" fn nr_terminal_select_all(number: u64) {
    with_shown(number, crate::terminal::Terminal::select_all);
}

/// Pastes `length` bytes of UTF-8 into the terminal, marked as a paste when the program
/// asked for that.
///
/// # Safety
/// `bytes` must point to `length` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_paste(number: u64, bytes: *const u8, length: usize) {
    // SAFETY: the caller passes `length` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, length) };
    let text = String::from_utf8_lossy(bytes);
    with_shown(number, |terminal| terminal.paste(&text));
}

/// Pastes `paths` into `terminal` as a terminal takes files dropped on it (`reference_text`),
/// so its program reads them as references; an agent attaches a picture pasted this way.
/// Nothing is entered: the person adds their words and presses Return. False when there are
/// no files, or the terminal has no program running to read them.
pub(crate) fn hand_references(terminal: &Terminal, paths: &[PathBuf]) -> bool {
    if paths.is_empty() || !terminal.activity().takes_references() {
        return false;
    }
    terminal.refer(paths);
    true
}

/// Where the drive's files `ids` are now; one that has left the drive is left out.
pub(crate) fn paths_of(ids: &[String]) -> Vec<PathBuf> {
    with_columns(|columns| {
        let workspace = columns.workspace();
        ids.iter()
            .filter_map(|id| workspace.path_of(id).ok())
            .collect()
    })
    .unwrap_or_default()
}

/// Files from outside the app, the newline-joined `paths`, were dropped on the terminal on
/// screen: its program is handed them (`hand_references`). False when it took nothing.
///
/// # Safety
/// `paths` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_drop(number: u64, paths: *const c_char) -> bool {
    // SAFETY: the caller passes a NUL-terminated string.
    let dropped: Vec<PathBuf> = ids_of(&unsafe { text_of(paths) })
        .into_iter()
        .map(PathBuf::from)
        .collect();
    with_shown(number, |terminal| hand_references(terminal, &dropped)).unwrap_or(false)
}

/// The drive's files `ids` (one per line) were dropped on the terminal on screen: its program
/// is handed them (`hand_references`). False when it took nothing.
///
/// # Safety
/// `ids` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_refer(number: u64, ids: *const c_char) -> bool {
    // SAFETY: the caller passes a NUL-terminated string.
    let dropped = paths_of(&ids_of(&unsafe { text_of(ids) }));
    with_shown(number, |terminal| hand_references(terminal, &dropped)).unwrap_or(false)
}

/// Pastes the paths of the drive's files `ids` into the session of the terminal file
/// `terminal_id`, as dropping files on a terminal does, so its program reads them as
/// references; an agent attaches a picture pasted this way. Nothing is entered: the person adds
/// their words and presses Return. False when that terminal has no program running to read
/// them, or none of the files is on the drive now.
pub(crate) fn reference_files(terminal_id: &str, ids: &[String]) -> bool {
    let paths = paths_of(ids);
    let sessions = app().sessions.relock();
    sessions
        .get(terminal_id)
        .is_some_and(|session| hand_references(session, &paths))
}

/// Tells the terminal whether it has the keyboard: its cursor is solid and blinks when it
/// does, an outline when it does not.
#[no_mangle]
pub extern "C" fn nr_terminal_focus(number: u64, focused: bool) {
    if focused {
        app().shown_terminals.relock().bring_front(number);
    }
    with_shown(number, |terminal| terminal.focus(focused));
}

/// The text an input method is composing, drawn at the cursor until it is committed; a
/// length of zero ends it.
///
/// # Safety
/// `bytes` must point to `length` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_compose(number: u64, bytes: *const u8, length: usize) {
    // SAFETY: the caller passes `length` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, length) };
    let text = String::from_utf8_lossy(bytes);
    with_shown(number, |terminal| terminal.compose(&text));
}

/// Fills `out` with where the terminal's cursor is drawn: x, y, width, height in the view's
/// pixels from its top left, for placing an input method's window. False with no terminal.
///
/// # Safety
/// `out` must point to storage for four floats.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_cursor_rect(number: u64, out: *mut f32) -> bool {
    let Some(rect) = with_shown(number, crate::terminal::Terminal::cursor_rect) else {
        return false;
    };
    // SAFETY: the caller passes storage for four floats.
    unsafe { std::ptr::copy_nonoverlapping(rect.as_ptr(), out, 4) };
    true
}

/// What a piece of a terminal's frame is (`NrTerminalPiece`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrTerminalPieceKind {
    /// A filled rectangle: a cell's background, a line, the cursor.
    Fill,
    /// Text set in the terminal font from a cell's top left, one character to a cell.
    Text,
}

/// One thing a terminal draws, in the view's pixels from its top left. A fill covers `width` ×
/// `height`. Text spans `cells` cells on a line `height` high; it is `text_length` bytes of the
/// frame's text from `text_from`, set in bold or italic as asked.
#[repr(C)]
pub struct NrTerminalPiece {
    pub kind: NrTerminalPieceKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: NrColor,
    pub cells: u32,
    pub text_from: usize,
    pub text_length: usize,
    pub bold: bool,
    pub italic: bool,
}

/// A terminal's frame: its background, then `count` pieces drawn in order over it. `text` holds
/// every text piece's bytes. `redraw_after_ms` is when to draw again for the cursor's blink; 0
/// when nothing changes until `nr_terminal_watch_frames` says so.
#[repr(C)]
pub struct NrTerminalFrame {
    pub background: NrColor,
    /// The blinking cursor's cell even in its off phase, so the picture stays still.
    /// All zeros for a cursor that does not blink.
    pub blinking_cursor: [f32; 4],
    pub pieces: *const NrTerminalPiece,
    pub count: usize,
    pub text: NrText,
    pub redraw_after_ms: u32,
}

fn ink_color(ink: crate::terminal::frame::Ink) -> NrColor {
    NrColor {
        red: f32::from(ink.rgb.r) / 255.0,
        green: f32::from(ink.rgb.g) / 255.0,
        blue: f32::from(ink.rgb.b) / 255.0,
        alpha: ink.alpha,
    }
}

/// A piece of a frame as the boundary hands it over; text sits on lines `line_height` high.
fn boundary_piece(piece: &crate::terminal::frame::Piece, line_height: f32) -> NrTerminalPiece {
    use crate::terminal::frame::Piece;
    match piece {
        Piece::Fill { rect, ink } => NrTerminalPiece {
            kind: NrTerminalPieceKind::Fill,
            x: rect[0],
            y: rect[1],
            width: rect[2],
            height: rect[3],
            color: ink_color(*ink),
            cells: 0,
            text_from: 0,
            text_length: 0,
            bold: false,
            italic: false,
        },
        Piece::Text {
            origin,
            cells,
            text,
            ink,
            face,
        } => NrTerminalPiece {
            kind: NrTerminalPieceKind::Text,
            x: origin[0],
            y: origin[1],
            width: 0.0,
            height: line_height,
            color: ink_color(*ink),
            cells: *cells as u32,
            text_from: text.start,
            text_length: text.len(),
            bold: face.is_bold(),
            italic: face.is_italic(),
        },
    }
}

/// A terminal frame's pieces and text, lent until the next `nr_terminal_frame`.
struct LentFrame {
    pieces: Vec<NrTerminalPiece>,
    text: String,
}

/// Fills `out` with what the terminal on screen as `number` shows now, read from its emulator
/// as the shell draws it with the rest of the window. False with no terminal. The pieces and
/// text are lent until the next call.
///
/// # Safety
/// `out` must point to writable storage for one `NrTerminalFrame`.
#[no_mangle]
pub unsafe extern "C" fn nr_terminal_frame(number: u64, out: *mut NrTerminalFrame) -> bool {
    static LENT: std::sync::Mutex<Option<LentFrame>> = std::sync::Mutex::new(None);
    let Some((frame, turn)) = with_shown(number, Terminal::frame).flatten() else {
        return false;
    };
    let line_height = frame.cursor_rect[3];
    let mut lent = LENT.relock();
    let lent = lent.insert(LentFrame {
        pieces: frame
            .pieces
            .iter()
            .map(|piece| boundary_piece(piece, line_height))
            .collect(),
        text: frame.text,
    });
    let redraw_after_ms = turn.map_or(0, |turn| {
        u32::try_from(turn.as_millis()).unwrap_or(u32::MAX).max(1)
    });
    // Over a skin's picture the terminal lays no ground of its own: the window's veil is it.
    let sheet = app().theme.relock().token(Token::Sheet).1 as f32;
    // SAFETY: the caller passes storage for one frame.
    unsafe {
        out.write(NrTerminalFrame {
            blinking_cursor: if frame.blinking {
                frame.cursor_rect
            } else {
                [0.0; 4]
            },
            background: ink_color(crate::terminal::frame::Ink {
                rgb: frame.background,
                alpha: sheet,
            }),
            pieces: lent.pieces.as_ptr(),
            count: lent.pieces.len(),
            text: NrText::borrowing(&lent.text),
            redraw_after_ms,
        });
    }
    true
}

/// Has `changed` called, from any thread, when a terminal on screen has something new to draw,
/// so the shell draws its window again: once until it takes that terminal's next frame
/// (`nr_terminal_frame`). Once, at launch.
#[no_mangle]
pub extern "C" fn nr_terminal_watch_frames(changed: extern "C" fn()) {
    crate::terminal::watch_frames(changed);
}

/// How many sessions quitting would interrupt: the ones working or waiting for the person
/// that end with the app. One a keeper holds runs on (ADR-0017), so it is not counted.
pub(crate) fn sessions_at_work() -> usize {
    use crate::terminal::activity::Activity;
    let sessions = app().sessions.relock();
    sessions
        .values()
        .filter(|session| !session.outlives_the_app())
        .filter_map(|session| {
            crate::sessions::listed_activity(
                session.activity(),
                session.agent().is_some(),
                session.busy(),
            )
        })
        .filter(|activity| matches!(activity, Activity::Working | Activity::NeedsYou))
        .count()
}

/// What the session of the terminal file `id` is doing, as the sessions list says it (a shell
/// running a program is at work); `None` when none runs.
pub(crate) fn session_activity(id: &str) -> Option<crate::terminal::activity::Activity> {
    if let Some(far) = Elsewhere::of(id) {
        return crate::remote::app::session(&far).map(|far| far.doing_what());
    }
    let sessions = app().sessions.relock();
    sessions.get(id).map(|session| {
        crate::sessions::listed_activity(
            session.activity(),
            session.agent().is_some(),
            session.busy(),
        )
        .unwrap_or_else(|| session.activity())
    })
}

/// Ends the session `id`, as its X or End Session does: its program stops, it leaves the open
/// sessions and the tabs showing it close or go back to their folder (`Columns::end_session`).
pub(crate) fn end_session(id: &str) {
    // A session of another computer ends there too, where that computer takes the message:
    // the row here is the session, not a view of it.
    if let Some(far) = Elsewhere::of(id) {
        crate::remote::app::end(&far);
        return places::end(&far);
    }
    let session = app().sessions.relock().remove(id);
    if let Some(session) = session {
        // The log of its conversation goes with it: the agent keeps its own record, which
        // another session takes the conversation up from.
        if let Some(conversation) = session.logged() {
            crate::sessions::bridge::forget(&crate::paths::get().bridge(), &conversation);
        }
        session.stop();
    }
    // Nothing of it comes back at the next launch.
    let metadata = places::with_own(|columns| {
        columns.end_session(id);
        columns.workspace().metadata_directory().to_path_buf()
    });
    if let Some(metadata) = metadata {
        keep_transcript(&metadata, id, "");
        keep_resume(&metadata, id, None);
    }
    watch_open_columns();
}

/// Keeps the open tabs for the next launch (`Columns::keep_tabs`). Call when the app quits,
/// before `nr_terminals_quit` moves throwaway terminals to the Trash.
#[no_mangle]
pub extern "C" fn nr_tabs_keep() {
    places::keep_tabs();
}

/// Leaves every terminal session as the app quits. One a keeper holds runs on and comes back
/// as it is (ADR-0017); any other ends. Each one's output and its agent's conversation are
/// kept all the same (`terminal::transcript`), to show above and resume in the session that
/// replaces one whose keeper is gone by the next launch, as after the computer restarts.
#[no_mangle]
pub extern "C" fn nr_terminals_quit() {
    let app = app();
    // The last agent's command is kept for the next launch's new terminals.
    agent_started_last();
    // Read before the sessions' lock, which the columns' lock never waits under.
    let metadata =
        places::with_own(|columns| columns.workspace().metadata_directory().to_path_buf());
    app.shown_terminals.relock().clear();
    let sessions: Vec<(String, Terminal)> = app.sessions.relock().drain().collect();
    // Those of other computers run on there.
    let (far, sessions): (Vec<_>, Vec<_>) = sessions
        .into_iter()
        .partition(|(id, _)| Elsewhere::of(id).is_some());
    for (_, session) in far {
        session.leave();
    }
    // Two of an agent in one folder can't each resume its latest conversation (`unclaimed`).
    let resumes = crate::terminal::resume::unclaimed(
        sessions
            .iter()
            .filter_map(|(id, session)| Some((id.clone(), session.resume_command()?)))
            .collect(),
    );
    for (id, session) in sessions {
        if let Some(metadata) = &metadata {
            keep_transcript(metadata, &id, &session.transcript());
            let resume = resumes.iter().find(|(each, _)| *each == id);
            keep_resume(
                metadata,
                &id,
                resume.map(|(_, resume)| resume.command.as_str()),
            );
        }
        session.leave();
    }
}

/// Keeps the command that resumes terminal `id`'s agent, or clears it for `None`
/// (`transcript::keep_resume`); a failure is only reported.
fn keep_resume(metadata: &Path, id: &str, command: Option<&str>) {
    if let Err(error) = crate::terminal::transcript::keep_resume(metadata, id, command) {
        eprintln!("the terminal's agent was not kept to resume: {error}");
    }
}

/// Keeps terminal `id`'s `text` (`transcript::keep`); a failure is only reported.
fn keep_transcript(metadata: &Path, id: &str, text: &str) {
    if let Err(error) = crate::terminal::transcript::keep(metadata, id, text) {
        eprintln!("the terminal's output was not kept: {error}");
    }
}

/// Whether a press that has travelled (`dx`, `dy`) points on a screen of `scale` pixels a
/// point has become a drag (`row_pointer::drag_starts`).
#[no_mangle]
pub extern "C" fn nr_drag_starts(dx: f64, dy: f64, scale: f64) -> bool {
    crate::list::row_pointer::drag_starts(dx, dy, scale)
}

/// One of the app's durations, delays and distances (`motion`), in milliseconds or points.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMotion {
    /// A popup's move.
    Popup,
    /// A dialog's panel.
    Dialog,
    /// A dialog's shade.
    Shade,
    Hover,
    TooltipDelay,
    /// The tooltip's skip window.
    TooltipSkip,
    SubmenuDelay,
    /// The slide's distance, in points.
    Slide,
}

#[no_mangle]
pub extern "C" fn nr_motion_number(which: NrMotion) -> f64 {
    use crate::motion as m;
    match which {
        NrMotion::Popup => m::POPUP_MS,
        NrMotion::Dialog => m::DIALOG_MS,
        NrMotion::Shade => m::SHADE_MS,
        NrMotion::Hover => m::HOVER_MS,
        NrMotion::TooltipDelay => m::TOOLTIP_DELAY_MS,
        NrMotion::TooltipSkip => m::TOOLTIP_SKIP_MS,
        NrMotion::SubmenuDelay => m::SUBMENU_DELAY_MS,
        NrMotion::Slide => m::SLIDE,
    }
}

/// Where a wheel or trackpad event goes (`scroll::route::Route`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrRoute {
    /// The scroller's own.
    Own,
    /// Handed on to the scroller around it.
    HandOn,
    /// Held until the gesture travels.
    Hold,
}

/// What a scroller remembers of a gesture from one event to the next: the core's own type,
/// which is `#[repr(C)]`.
pub use crate::scroll::route::Latch as NrLatch;

/// Where an event goes, the latch to hand back with the next, and the route's name for a
/// check's trace.
#[repr(C)]
pub struct NrScrollRoute {
    pub route: NrRoute,
    pub latch: NrLatch,
    pub name: NrText,
}

/// Which scroller takes a wheel or trackpad event (`scroll::route::route`). `latch` is what
/// the scroller remembered from the event before (`Free` at first).
#[no_mangle]
pub extern "C" fn nr_scroll_route(
    dx: f64,
    dy: f64,
    phase: u32,
    momentum: u32,
    sideways: bool,
    latch: NrLatch,
) -> NrScrollRoute {
    use crate::scroll::route::{Route, Scroll};
    let (route, latch) = crate::scroll::route::route(
        Scroll {
            dx,
            dy,
            phase,
            momentum,
        },
        sideways,
        latch,
    );
    let (route, name) = match route {
        Route::Own => (NrRoute::Own, "own"),
        Route::HandOn => (NrRoute::HandOn, "handon"),
        Route::Hold => (NrRoute::Hold, "hold"),
    };
    NrScrollRoute {
        route,
        latch,
        name: NrText::borrowing(name),
    }
}

/// Where a scroller the app draws is scrolled to from `offset` after a wheel's travel `delta`
/// (positive further in) counted in `unit`, showing `shown` of `length`
/// (`scroll::route::wheel_scrolled`).
#[no_mangle]
pub extern "C" fn nr_wheel_scrolled(
    offset: f64,
    delta: f64,
    unit: u32,
    shown: f64,
    length: f64,
) -> f64 {
    crate::scroll::route::wheel_scrolled(offset, delta, unit, shown, length)
}

/// A wheel's travel `delta` counted in `unit`, in points (`scroll::route::wheel_points`), for a
/// scroller the app draws whose offset the core holds to its ends as it lays it out.
#[no_mangle]
pub extern "C" fn nr_wheel_points(delta: f64, unit: u32) -> f64 {
    crate::scroll::route::wheel_points(delta, unit)
}

/// One of the numbers the video controls are drawn with (`player::video_controls`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrControlsNumber {
    /// A glyph's width.
    Glyph,
    /// A knob's.
    Knob,
    /// The bar's ground strength.
    TrackAlpha,
    /// The loaded part's.
    LoadedAlpha,
    /// How many stops the shade has.
    ShadeStops,
    /// The strength of a ground at its fullest, which the scrub bar's preview waits on.
    GroundAlpha,
    /// The scrub bar's preview's corners.
    PreviewCorner,
    /// The room either side of the words in the preview's pill of time.
    PreviewPad,
    /// How many moments the preview shows across the length.
    PreviewSteps,
    /// How many moments either side of the one shown are read ahead.
    PreviewAhead,
}

#[no_mangle]
pub extern "C" fn nr_video_controls_number(which: NrControlsNumber) -> f64 {
    use crate::preview::player::video_controls as controls;
    match which {
        NrControlsNumber::Glyph => controls::GLYPH,
        NrControlsNumber::Knob => controls::KNOB,
        NrControlsNumber::TrackAlpha => controls::TRACK_ALPHA,
        NrControlsNumber::LoadedAlpha => controls::LOADED_ALPHA,
        NrControlsNumber::ShadeStops => controls::SHADE_STOPS.len() as f64,
        NrControlsNumber::GroundAlpha => controls::VOLUME_GROUND_ALPHA,
        NrControlsNumber::PreviewCorner => controls::PREVIEW_CORNER,
        NrControlsNumber::PreviewSteps => controls::PREVIEW_STEPS,
        NrControlsNumber::PreviewAhead => controls::PREVIEW_AHEAD,
        NrControlsNumber::PreviewPad => controls::PREVIEW_PAD,
    }
}

/// Stop `index` of the shade under the controls: how far down the shade it is, or with
/// `strength` how black.
#[no_mangle]
pub extern "C" fn nr_video_controls_shade(index: usize, strength: bool) -> f64 {
    crate::preview::player::video_controls::SHADE_STOPS
        .get(index)
        .map_or(0.0, |stop| if strength { stop.1 } else { stop.0 })
}

/// The menu part-way through opening: `row` -1 the sheet (`out`: its size about its bottom
/// right corner, its strength), else a row of the main menu counted from the bottom (`out`:
/// its strength, how far below its place it is) (`player::video_controls::menu_entrance`).
///
/// # Safety
/// `out` must point to writable storage for 2 numbers.
#[no_mangle]
pub unsafe extern "C" fn nr_video_menu_entrance(row: i32, since_ms: f64, out: *mut f64) {
    use crate::preview::player::video_controls::{menu_entrance, menu_row_entrance};
    if out.is_null() {
        return;
    }
    let (a, b) = if row < 0 {
        menu_entrance(since_ms)
    } else {
        menu_row_entrance(row as usize, since_ms)
    };
    // SAFETY: the caller passes storage for 2 numbers.
    unsafe { std::slice::from_raw_parts_mut(out, 2) }.copy_from_slice(&[a, b]);
}

/// Which of the player's menus is open.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMenuShown {
    Closed,
    /// The menu.
    Main,
    /// The list of speeds.
    Speeds,
}

/// The menu behind the opened video's three dots, as it stands over a picture.
#[repr(C)]
pub struct NrVideoMenu {
    pub kind: NrMenuShown,
    /// How many rows it has, and which has the keyboard.
    pub rows: u32,
    pub focus: u32,
    /// The row of the list of speeds that is ticked.
    pub ticked: u32,
    /// The sheet: left, top, width, height.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The menu over a picture `width` by `height` (`player::video_controls::Menu`).
#[no_mangle]
pub extern "C" fn nr_video_menu(width: f64, height: f64) -> NrVideoMenu {
    use crate::preview::player::video_controls::{ticked_speed, Menu};
    let (menu, rate) = with_preview(|preview| (preview.menu(), preview.info().rate))
        .unwrap_or((Menu::Closed, 1.0));
    let sheet = menu.frame(width, height);
    NrVideoMenu {
        kind: menu.kind(),
        rows: menu.rows() as u32,
        focus: menu.focus().unwrap_or(0) as u32,
        ticked: ticked_speed(rate) as u32 + 1,
        x: sheet.x,
        y: sheet.y,
        width: sheet.width,
        height: sheet.height,
    }
}

/// Row `index` of the open menu: `out` takes its top and its height over the picture (it may
/// lie outside the sheet, which clips it). False when there is no such row.
///
/// # Safety
/// `out` must point to writable storage for 2 numbers.
#[no_mangle]
pub unsafe extern "C" fn nr_video_menu_row(
    index: u32,
    width: f64,
    height: f64,
    out: *mut f64,
) -> bool {
    let Some(row) =
        with_preview(|preview| preview.menu().row(index as usize, width, height)).flatten()
    else {
        return false;
    };
    if !out.is_null() {
        // SAFETY: the caller passes storage for 2 numbers.
        unsafe { std::slice::from_raw_parts_mut(out, 2) }.copy_from_slice(&[row.y, row.height]);
    }
    true
}

/// The picture row `index` of the open menu shows at its left (`glyph::MediaGlyph`); empty for
/// none. Valid for as long as the app runs.
#[no_mangle]
pub extern "C" fn nr_video_menu_glyph(index: u32) -> NrText {
    let glyph = with_preview(Preview::menu).and_then(|menu| menu.row_glyph(index as usize));
    NrText::borrowing(glyph.map_or("", crate::glyph::MediaGlyph::name))
}

/// What row `index` of the open menu says; with `second`, its second line ("Off" under
/// Captions), empty for a row that has none. Valid until the next call that lends text.
#[no_mangle]
pub extern "C" fn nr_video_menu_label(index: u32, second: bool) -> NrText {
    let menu =
        with_preview(Preview::menu).unwrap_or(crate::preview::player::video_controls::Menu::Closed);
    lend(
        menu.label(index as usize, second, interface_language())
            .unwrap_or("")
            .to_owned(),
    )
}

/// One of the numbers the player's menu is drawn with (`player::video_controls`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMenuNumber {
    Corner,
    /// Its shadow's drop.
    ShadowDrop,
    ShadowBlur,
    /// Its shadow's strength.
    ShadowAlpha,
    /// The grey of the row in focus.
    FocusGrey,
    /// The words' strength.
    InkAlpha,
    /// The second line's.
    QuietAlpha,
    /// The font's size.
    Font,
    /// A line's height.
    Line,
    /// Where a row's picture starts.
    IconX,
    /// The picture's size.
    Icon,
    /// Where the menu's words start.
    WordsX,
    /// Where a choice's words start.
    ChoiceX,
    /// The tick's size.
    Tick,
    /// How far short of the right edge it ends.
    TickRight,
}

#[no_mangle]
pub extern "C" fn nr_video_menu_number(which: NrMenuNumber) -> f64 {
    use crate::preview::player::video_controls as controls;
    use NrMenuNumber as N;
    match which {
        N::Corner => controls::MENU_CORNER,
        N::ShadowDrop => controls::MENU_SHADOW.0,
        N::ShadowBlur => controls::MENU_SHADOW.1,
        N::ShadowAlpha => controls::MENU_SHADOW.2,
        N::FocusGrey => controls::MENU_FOCUS_GREY,
        N::InkAlpha => controls::MENU_INK_ALPHA,
        N::QuietAlpha => controls::MENU_QUIET_ALPHA,
        N::Font => controls::MENU_FONT,
        N::Line => controls::MENU_LINE,
        N::IconX => controls::MENU_ICON_X,
        N::Icon => controls::MENU_ICON,
        N::WordsX => controls::MENU_WORDS_X,
        N::ChoiceX => controls::MENU_CHOICE_X,
        N::Tick => controls::MENU_TICK,
        N::TickRight => controls::MENU_TICK_RIGHT,
    }
}

/// Plays at `rate` times the file's own speed (0.25 to 2), sound and picture.
pub(crate) fn preview_set_rate(rate: f64) {
    with_preview(|preview| preview.set_rate(rate));
}

/// The file the preview plays. Valid until the next call that lends text.
#[no_mangle]
pub extern "C" fn nr_preview_path() -> NrText {
    lend(with_preview(|preview| preview.path().to_owned()).unwrap_or_default())
}

/// Where a picture `width` by `height` sits on a screen it fills
/// (`player::video_controls::fullscreen_fit`). `out` takes its box: left, top, width, height.
///
/// # Safety
/// `out` must point to writable storage for 4 numbers.
#[no_mangle]
pub unsafe extern "C" fn nr_video_fullscreen_fit(
    width: f64,
    height: f64,
    screen_width: f64,
    screen_height: f64,
    out: *mut f64,
) {
    if out.is_null() {
        return;
    }
    let fitted = crate::preview::player::video_controls::fullscreen_fit(
        width,
        height,
        screen_width,
        screen_height,
    );
    // SAFETY: the caller passes storage for 4 numbers.
    unsafe { std::slice::from_raw_parts_mut(out, 4) }.copy_from_slice(&[
        fitted.x,
        fitted.y,
        fitted.width,
        fitted.height,
    ]);
}

/// The shapes of a glyph of the media controls (`glyph::MediaGlyph`), SVG elements in a
/// `glyph::MEDIA_BOX`-unit box; empty for a name that is none. Valid for as long as the app runs.
///
/// # Safety
/// `name` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_media_glyph_shapes(name: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let name = unsafe { text_of(name) };
    NrText::borrowing(
        crate::glyph::MediaGlyph::named(&name).map_or("", crate::glyph::MediaGlyph::shapes),
    )
}

/// The side of the box a media glyph's shapes are drawn in (`glyph::MEDIA_BOX`).
#[no_mangle]
pub extern "C" fn nr_media_glyph_box() -> u32 {
    crate::glyph::MEDIA_BOX
}

/// Whether the menu's Download asks where to save a copy of the open file. False in an
/// unattended run, which has nobody to answer; it logs what it would have done instead.
#[no_mangle]
pub extern "C" fn nr_preview_download_asks() -> bool {
    if !crate::launch::get().unattended {
        return true;
    }
    let path = with_preview(|preview| preview.path().to_owned()).unwrap_or_default();
    eprintln!("video menu: Download would ask where to save a copy of {path}");
    false
}

/// Saves a copy of the open file at `target` (`preview::copy_replacing`). Returns why not, or
/// an empty text. Valid until the next call that lends text.
///
/// # Safety
/// `target` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_preview_save_copy(target: *const c_char) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let target = unsafe { text_of(target) };
    let Some(source) = with_preview(|preview| preview.path().to_owned()) else {
        return lend("no file is open".to_owned());
    };
    lend(
        crate::preview::copy_replacing(Path::new(&source), Path::new(&target))
            .err()
            .map_or_else(String::new, |error| error.to_string()),
    )
}

/// One player's controls (`player::video_controls::Controls`): over the open file's picture or
/// for its sound, or a page's player's, which rests while its block's player is not awake.
pub struct NrControls {
    controls: crate::preview::player::video_controls::Controls,
    /// The page player's block; `None` for the open file's controls.
    block: Option<String>,
    file_bytes: u64,
    /// The time line's parts as last handed out.
    lent: [String; 3],
    /// The scrub bar's preview's time as last handed out.
    preview_time: String,
}

/// Makes the controls of a picture or of a sound (`sound`) whose file at `path` is `file_bytes`
/// long, for the open file (`block` empty) or for a page's player, at `now` on the platform's
/// clock. A video's preview over its scrub bar takes the file's shape. Free them with
/// `nr_controls_free`.
///
/// # Safety
/// `block` and `path` must point to NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_new(
    sound: bool,
    file_bytes: u64,
    block: *const c_char,
    path: *const c_char,
    now: f64,
) -> *mut NrControls {
    use crate::preview::player::video_controls::{Controls, Style};
    // SAFETY: the caller passes NUL-terminated strings.
    let (block, path) = unsafe { (text_of(block), text_of(path)) };
    let mut controls = Controls::new(if sound { Style::Sound } else { Style::Video }, now);
    if !sound {
        if let Some((width, height)) = crate::media::probe_once(Path::new(&path)).dimensions {
            controls.set_shape(f64::from(width), f64::from(height));
        }
    }
    Box::into_raw(Box::new(NrControls {
        controls,
        block: (!block.is_empty()).then_some(block),
        file_bytes,
        lent: Default::default(),
        preview_time: String::new(),
    }))
}

/// Frees controls made by `nr_controls_new`.
///
/// # Safety
/// `controls` must be null or controls from `nr_controls_new`; they are not used again.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_free(controls: *mut NrControls) {
    if !controls.is_null() {
        // SAFETY: the caller gives up controls `nr_controls_new` made.
        drop(unsafe { Box::from_raw(controls) });
    }
}

/// What the controls show: their page player's state at rest, or else the open file's.
fn controls_playback(controls: &NrControls) -> crate::preview::player::video_controls::Playback {
    use crate::preview::player::video_controls::{Menu, Playback};
    if let Some(resting) = controls
        .block
        .as_deref()
        .and_then(|block| page_players().resting(block))
    {
        return resting;
    }
    let (info, menu) = with_preview(|preview| (preview.info(), preview.menu()))
        .unwrap_or((crate::preview::PreviewInfo::default(), Menu::Closed));
    Playback {
        playing: info.playing,
        position_seconds: info.position_seconds,
        duration_seconds: info.duration_seconds,
        has_audio: info.has_audio,
        muted: info.muted,
        volume: info.volume,
        fullscreen: info.fullscreen,
        has_played: info.has_played,
        menu,
        resting: false,
    }
}

fn controls_clock(now: f64) -> crate::preview::player::video_controls::Clock {
    let launch = crate::launch::get();
    crate::preview::player::video_controls::Clock {
        now,
        entrance: launch.held_ms(true),
        exit: launch.held_ms(false),
    }
}

/// The time line the controls write: its two parts over a picture ("0:03", "/ 0:05") and the
/// whole of it on a sound's pill.
#[repr(C)]
pub struct NrControlsClock {
    pub first: NrText,
    pub second: NrText,
    pub whole: NrText,
}

/// The controls' time line now. Valid until the next call of this for the same controls.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_clock(controls: *mut NrControls) -> NrControlsClock {
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &mut *controls };
    let shown = controls_playback(controls);
    let (first, second) =
        crate::preview::player::clock_parts(shown.position_seconds, shown.duration_seconds);
    let whole = crate::preview::player::clock_text(shown.position_seconds, shown.duration_seconds);
    controls.lent = [first, second, whole];
    NrControlsClock {
        first: NrText::borrowing(&controls.lent[0]),
        second: NrText::borrowing(&controls.lent[1]),
        whole: NrText::borrowing(&controls.lent[2]),
    }
}

/// The pointer came onto the controls `width` by `height`, or moved over them, to (`x`, `y`)
/// at `now`.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_pointer(
    controls: *mut NrControls,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
    now: f64,
) {
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &mut *controls };
    let shown = controls_playback(controls);
    controls
        .controls
        .pointer_moved(width, height, x, y, shown.has_audio, controls_clock(now));
}

/// The pointer left the controls at `now`.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_exit(controls: *mut NrControls, now: f64) {
    // SAFETY: the caller passes live controls.
    unsafe { &mut *controls }
        .controls
        .pointer_left(controls_clock(now));
}

/// A round ground the controls draw: rgb(32, 33, 36) at `strength`, when `shown`.
#[repr(C)]
pub struct NrControlsGround {
    pub shown: bool,
    pub rect: NrRect,
    pub strength: f64,
}

/// The controls over a picture as they are drawn now (`player::video_controls::VideoFrame`).
/// A glyph is its name (`nr_media_glyph_shapes`), empty for a button not drawn.
#[repr(C)]
pub struct NrVideoFrame {
    /// False once the panel has faded out: nothing is drawn.
    pub shown: bool,
    /// The panel with the shade, and the buttons inside it as a group of their own.
    pub panel: f64,
    pub buttons: f64,
    pub shade: NrRect,
    pub play: NrRect,
    pub play_glyph: NrText,
    pub mute: NrRect,
    pub mute_glyph: NrText,
    pub fullscreen: NrRect,
    pub fullscreen_glyph: NrText,
    pub overflow: NrRect,
    pub overflow_glyph: NrText,
    /// The ground the pointer left, fading out, then the one under it.
    pub left_ground: NrControlsGround,
    pub ground: NrControlsGround,
    /// The row the time's words are set in, and where each part starts when it is written.
    pub words: NrRect,
    pub first_shown: bool,
    pub first_x: f64,
    pub second_shown: bool,
    pub second_x: f64,
    /// The open volume control: its ground at `volume_strength`, and its slider's bar filled
    /// to `volume_level` while it shows.
    pub volume_shown: bool,
    pub volume_ground: NrRect,
    pub volume_strength: f64,
    pub slider_shown: bool,
    pub volume_bar: NrRect,
    pub volume_level: f64,
    /// The scrub bar: what is loaded, what has played, and whether its knob shows.
    pub track: NrRect,
    pub loaded: f64,
    pub played: f64,
    pub knob: bool,
    /// The menu open (`nr_video_menu`), and how many milliseconds since it opened, for its
    /// entrance (`nr_video_menu_entrance`).
    pub menu: NrMenuShown,
    pub menu_since_ms: f64,
    /// The preview over the scrub bar (`player::video_controls::scrub_preview`): the picture of
    /// the file `preview_seconds` in, and at its foot the time under the pointer, in a pill
    /// centred in `preview_line`.
    pub preview_shown: bool,
    pub preview_picture: NrRect,
    pub preview_line: NrRect,
    pub preview_time: NrText,
    pub preview_seconds: f64,
    /// How far apart the moments the preview shows are.
    pub preview_step_seconds: f64,
}

fn controls_ground(
    ground: Option<(crate::preview::player::video_controls::Rect, f64)>,
) -> NrControlsGround {
    let (rect, strength) = ground.unwrap_or_default();
    NrControlsGround {
        shown: ground.is_some(),
        rect: nr_rect(rect),
        strength,
    }
}

fn glyph_name(glyph: Option<crate::glyph::MediaGlyph>) -> NrText {
    NrText::borrowing(glyph.map_or("", crate::glyph::MediaGlyph::name))
}

/// The controls over a picture `width` by `height` at `now`, the time's two parts
/// (`nr_controls_clock`) `first_width` and `second_width` wide as the platform sets them. The
/// preview's time is valid until the next call of this for the same controls.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_video_frame(
    controls: *mut NrControls,
    width: f64,
    height: f64,
    now: f64,
    first_width: f64,
    second_width: f64,
) -> NrVideoFrame {
    use crate::preview::player::video_controls::Rect;
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &mut *controls };
    let shown = controls_playback(controls);
    let frame = controls.controls.video_frame(
        width,
        height,
        &shown,
        controls.file_bytes,
        controls_clock(now),
        (first_width, second_width),
    );
    let shown = frame.is_some();
    let frame = frame.unwrap_or(crate::preview::player::video_controls::VideoFrame {
        panel: 0.0,
        buttons: 0.0,
        laid: crate::preview::player::video_controls::layout(width, height, false),
        play: None,
        mute: None,
        fullscreen: None,
        overflow: None,
        grounds: [None, None],
        time: (None, None),
        volume: None,
        loaded: 0.0,
        played: 0.0,
        knob: false,
        menu: NrMenuShown::Closed,
        menu_since_ms: 0.0,
        preview: None,
    });
    let laid = frame.laid;
    let preview = frame.preview;
    controls.preview_time = preview
        .map(|preview| crate::preview::player::format_timestamp(preview.at_seconds))
        .unwrap_or_default();
    let (volume_strength, slider) = frame.volume.unwrap_or((0.0, None));
    NrVideoFrame {
        shown,
        panel: frame.panel,
        buttons: frame.buttons,
        shade: nr_rect(laid.shade),
        play: nr_rect(laid.play),
        play_glyph: glyph_name(frame.play),
        mute: nr_rect(laid.mute),
        mute_glyph: glyph_name(frame.mute),
        fullscreen: nr_rect(laid.fullscreen),
        fullscreen_glyph: glyph_name(frame.fullscreen),
        overflow: nr_rect(laid.overflow),
        overflow_glyph: glyph_name(frame.overflow),
        left_ground: controls_ground(frame.grounds[0]),
        ground: controls_ground(frame.grounds[1]),
        words: nr_rect(Rect {
            x: laid.time_x,
            ..laid.row
        }),
        first_shown: frame.time.0.is_some(),
        first_x: frame.time.0.unwrap_or(0.0),
        second_shown: frame.time.1.is_some(),
        second_x: frame.time.1.unwrap_or(0.0),
        volume_shown: frame.volume.is_some(),
        volume_ground: nr_rect(laid.volume_ground),
        volume_strength,
        slider_shown: slider.is_some(),
        volume_bar: nr_rect(laid.volume_bar),
        volume_level: slider.unwrap_or(0.0),
        track: nr_rect(laid.track),
        loaded: frame.loaded,
        played: frame.played,
        knob: frame.knob,
        menu: frame.menu,
        menu_since_ms: frame.menu_since_ms,
        preview_shown: preview.is_some(),
        preview_picture: nr_rect(preview.map_or_else(Rect::default, |preview| preview.picture)),
        preview_line: nr_rect(preview.map_or_else(Rect::default, |preview| preview.line)),
        preview_time: NrText::borrowing(&controls.preview_time),
        preview_seconds: preview.map_or(0.0, |preview| preview.moment_seconds),
        preview_step_seconds: preview.map_or(0.0, |preview| preview.step_seconds),
    }
}

/// A sound's pill as it is drawn now (`player::video_controls::SoundFrame`): on its `ground`,
/// each button's glyph (`nr_media_glyph_shapes`) over the whole button in `ink`, empty for a
/// button not drawn; the time in `ink`; the bar in `track` with what has played in `ink`.
#[repr(C)]
pub struct NrSoundFrame {
    pub ground: crate::board::ffi::NrRgba,
    pub ink: crate::board::ffi::NrRgba,
    pub track_ink: crate::board::ffi::NrRgba,
    pub play: NrRect,
    pub play_glyph: NrText,
    /// The top-left of the time's 18 pt line.
    pub time_x: f64,
    pub time_y: f64,
    pub track: NrRect,
    pub played: f64,
    pub knob: bool,
    /// The menu's dots, and the speaker (when the file has sound), crossed out when muted.
    pub more: NrRect,
    pub more_glyph: NrText,
    pub mute: NrRect,
    pub mute_glyph: NrText,
}

/// A sound's pill `width` by `height`, its time line (`nr_controls_clock`) `clock_width` wide as
/// the platform sets it.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_sound_frame(
    controls: *mut NrControls,
    width: f64,
    height: f64,
    clock_width: f64,
) -> NrSoundFrame {
    use crate::preview::player::sound_controls::{GROUND, INK, TRACK_ALPHA};
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &mut *controls };
    let shown = controls_playback(controls);
    let frame = controls
        .controls
        .sound_frame(width, height, &shown, clock_width);
    let colour = |[red, green, blue]: [f64; 3], alpha: f64| crate::board::ffi::NrRgba {
        red,
        green,
        blue,
        alpha,
    };
    NrSoundFrame {
        ground: colour(GROUND, 1.0),
        ink: colour(INK, 1.0),
        track_ink: colour(INK, TRACK_ALPHA),
        play: nr_rect(frame.laid.play),
        play_glyph: glyph_name(Some(frame.play)),
        time_x: frame.laid.time_x,
        time_y: frame.laid.time_y,
        track: nr_rect(frame.laid.track),
        played: frame.played,
        knob: frame.knob,
        more: nr_rect(frame.laid.more),
        more_glyph: glyph_name(Some(frame.more)),
        mute: nr_rect(frame.laid.mute),
        mute_glyph: glyph_name(frame.mute),
    }
}

/// What a press on the controls left for the shell.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrControlsPress {
    Done,
    /// Wake the page's player (`nr_page_player_wake`) and press again.
    Wake,
    /// Follow the drag with `nr_controls_drag` until the button is let go, then
    /// `nr_controls_release`.
    Drag,
    /// Ask where to save a copy of the file (the menu's Download).
    Download,
    /// Fill the screen with the picture or stop, as `nr_preview_info().fullscreen` says.
    Fullscreen,
}

/// A press at (`x`, `y`) on the controls `width` by `height` at `now`, the `clicks`th of a run
/// of clicks, the time line (`nr_controls_clock`) `clock_width` wide: the core does what it asks
/// (`player::video_controls::Press`) and returns what is left for the shell.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn nr_controls_press(
    controls: *mut NrControls,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
    clicks: u32,
    now: f64,
    clock_width: f64,
) -> NrControlsPress {
    use crate::preview::player::video_controls::{Chosen, FullscreenAsk, Press};
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &mut *controls };
    let shown = controls_playback(controls);
    let Some(press) = controls.controls.press(
        width,
        height,
        x,
        y,
        &shown,
        controls_clock(now),
        clock_width,
    ) else {
        return NrControlsPress::Done;
    };
    let fill = || {
        with_preview(|preview| preview.ask_fullscreen(FullscreenAsk::Toggle));
        NrControlsPress::Fullscreen
    };
    match press {
        Press::Wake => NrControlsPress::Wake,
        // An open menu takes every press: on a row it does what the row does, anywhere else it
        // only closes.
        Press::Menu => match with_preview(|preview| preview.press_menu(x, y, width, height)) {
            Some(Chosen::Download) => NrControlsPress::Download,
            _ => NrControlsPress::Done,
        },
        Press::ToggleMenu => {
            with_preview(Preview::toggle_menu);
            NrControlsPress::Done
        }
        Press::Fullscreen => fill(),
        Press::Play => {
            with_preview(Preview::toggle_playing);
            NrControlsPress::Done
        }
        Press::Mute => {
            with_preview(|preview| preview.set_muted(!shown.muted));
            NrControlsPress::Done
        }
        Press::Volume(_) => {
            controls_drag(controls, x);
            NrControlsPress::Drag
        }
        Press::Scrub(_) => {
            with_preview(Preview::begin_scrub);
            controls_drag(controls, x);
            NrControlsPress::Drag
        }
        Press::Picture => {
            with_preview(Preview::toggle_playing);
            if clicks == 2 {
                fill()
            } else {
                NrControlsPress::Done
            }
        }
    }
}

/// What a drag to `x` of what a press holds does: the volume slider sets the volume (a muted
/// file sounds again); the scrub bar moves the file to that share of its length.
fn controls_drag(controls: &mut NrControls, x: f64) {
    use crate::preview::player::video_controls::Drag;
    match controls.controls.drag(x) {
        Some(Drag::Volume(volume)) => {
            with_preview(|preview| {
                preview.set_muted(false);
                preview.set_volume(volume);
            });
        }
        Some(Drag::Seek(share)) => {
            with_preview(|preview| preview.seek_share(share));
        }
        None => {}
    }
}

/// The pointer moved to `x`, its button held since a press that answered 2.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_drag(controls: *mut NrControls, x: f64) {
    // SAFETY: the caller passes live controls.
    controls_drag(unsafe { &mut *controls }, x);
}

/// The button held since a press that answered 2 is let go: a drag on the scrub bar ends, a
/// file it paused playing again.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_release(controls: *mut NrControls) {
    use crate::preview::player::video_controls::Hold;
    // SAFETY: the caller passes live controls.
    if let Some(Hold::Scrub(_)) = unsafe { &mut *controls }.controls.release() {
        with_preview(Preview::end_scrub);
    }
}

/// What a key on the controls left for the shell.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrControlsKey {
    /// The key is not the player's: it goes on to whoever is next.
    PassOn,
    /// Wake the page's player and send the key again.
    Wake,
    /// The open menu took it.
    Menu,
    /// The player took it (its sound output and full screen may follow).
    Player,
    /// The menu's Download, as a press on it.
    Download,
}

/// A key on the controls `width` by `height`; one with ⌘, Control or ⌥ held is never the
/// player's.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_key(
    controls: *mut NrControls,
    press: NrKeyPress,
    width: f64,
    height: f64,
) -> NrControlsKey {
    use crate::preview::player::video_controls::{Chosen, KeyRoute};
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &*controls };
    let shown = controls_playback(controls);
    match controls.controls.route_key(
        crate::preview::player::Key::from_press(press.key),
        !press.modified(),
        &shown,
    ) {
        KeyRoute::Pass => NrControlsKey::PassOn,
        KeyRoute::Wake => NrControlsKey::Wake,
        KeyRoute::Menu(key) => {
            match with_preview(|preview| preview.menu_key(key, width, height)).flatten() {
                Some(Chosen::Download) => NrControlsKey::Download,
                Some(_) => NrControlsKey::Menu,
                None => NrControlsKey::PassOn,
            }
        }
        KeyRoute::Player(key) => {
            if with_preview(|preview| preview.key(key)).unwrap_or(false) {
                NrControlsKey::Player
            } else {
                NrControlsKey::PassOn
            }
        }
    }
}

/// Whether a press at (`x`, `y`) is the controls' to take: a page's player leaves a press on
/// none of its buttons and bars to the page, which selects the block (over a video, the picture
/// is the block's); the open file's controls take every press.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_takes_press(
    controls: *mut NrControls,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
) -> bool {
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &*controls };
    controls.block.is_none()
        || controls
            .controls
            .operates(width, height, x, y, &controls_playback(controls))
}

/// A wheel travelled `down` (positive down) counted in `unit` (0 points, 3 clicks:
/// `scroll::route::wheel_points`) at (`x`, `y`) of the controls: over the open list of speeds it
/// scrolls the list. Returns whether it did.
///
/// # Safety
/// `controls` must be controls from `nr_controls_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_controls_wheel(
    controls: *mut NrControls,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
    down: f64,
    unit: u32,
) -> bool {
    // SAFETY: the caller passes live controls.
    let controls = unsafe { &*controls };
    if !controls
        .controls
        .wheel_scrolls(width, height, x, y, &controls_playback(controls))
    {
        return false;
    }
    let down = crate::scroll::route::wheel_points(down, unit);
    with_preview(|preview| preview.scroll_menu(down, width, height));
    true
}

/// Drops the list's rows `ids` on a folder row or the list's empty space (`Columns::list_drop`).
/// Returns why not, or an empty text.
///
/// # Safety
/// `ids` and `target` must point to NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn nr_list_drop(ids: *const c_char, target: *const c_char) -> NrText {
    // SAFETY: the caller passes NUL-terminated strings.
    let (ids, target) = unsafe { (ids_of(&text_of(ids)), text_of(target)) };
    file_operation(|columns| {
        columns.list_drop(&ids, (!target.is_empty()).then_some(target.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::{nr_preview_close, nr_preview_open, with_preview};

    #[test]
    fn only_a_folder_that_is_there_and_unwatched_needs_looking_at() {
        let folder = tempfile::tempdir().unwrap();
        let there = folder.path().to_path_buf();
        let missing = there.join("data");
        assert!(!super::needs_looking_at(&[missing.clone()].into()));
        assert!(super::needs_looking_at(&[missing, there].into()));
    }

    #[test]
    fn a_player_let_go_after_the_next_opened_leaves_the_next_ones_file() {
        crate::start();
        let path = std::ffi::CString::new("/nowhere/clip.mp4").expect("a path");
        // SAFETY: a NUL-terminated path.
        let first = unsafe { nr_preview_open(path.as_ptr()) };
        // SAFETY: a NUL-terminated path.
        let second = unsafe { nr_preview_open(path.as_ptr()) };
        assert!(
            !nr_preview_close(first),
            "the first file was already closed"
        );
        assert!(
            with_preview(|_| ()).is_some(),
            "the second file still plays"
        );
        assert!(nr_preview_close(second));
        assert!(with_preview(|_| ()).is_none());
    }
}
