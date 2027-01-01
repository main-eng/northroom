//! A terminal, filling the tab, beside the sidebar, or as one of several tiles (`terminals`). It
//! draws the core's frame of the grid with the rest of the window, as Zed's terminal element
//! does: cell backgrounds and lines as quads, and each run of text set in the terminal font by
//! GPUI's text system with every glyph on its cell. It forwards input to the core: keys,
//! composed text, mouse, wheel and clipboard. The core owns the emulation, the process, what is
//! drawn where and what each key sends (`nr_terminal_*`).
//!
//! The shell measures the terminal font's cell and sends the core the view's size at most once
//! a frame, while drawing; the core changes the grid only when a whole cell is gained or lost.
//!
//! A session whose agent's conversation the core can read may show as that conversation in
//! place of the grid (`conversation`). The terminal stays attached under it and takes the keys.
//!
//! With ⌘ held (Control elsewhere) the link, address or path under the pointer is underlined
//! and a press opens it (`terminal::links`): a web address in the default browser, or with ⌥ also
//! held in the other (`kit::platform::follow_address`); ⌘F finds in the grid's text (`find`).

pub(super) mod conversation;
mod find;

use super::{Ask, Screen, microphone, options};
use crate::script::probe::Probe;
use crate::script::{Answer, Pointer, Route, Step, Table};
use conversation::{Control, FADE_STEPS, Said, faded};
use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight,
    HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Task, TextAlign, TextRun, UTF16Selection, Window, canvas,
    point, prelude::FluentBuilder, px, size,
};
use kit::controls::input::{
    Changed as FieldTyped, Command as FieldKey, Copy as FieldCopy, Down as FieldDown, Field,
    NewLine as FieldNewLine, Paste as FieldPaste, SelectAll as FieldSelectAll, Up as FieldUp,
};
use kit::lists::chip;
use kit::menu::Run;
use kit::nr::*;
use kit::platform::{read_clipboard, write_clipboard};
use kit::text_menu::{self, Takes};
use northroom_core::menus::Role;
use northroom_core::menus::ffi::menu_text;
use northroom_core::sessions::conversation::ffi::{Which, conversation_option_picked};
use northroom_core::terminal::ffi::{
    Opened, terminal_address_at, terminal_open_link, terminal_point, terminal_press_for_menu,
};
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// The key contexts of a terminal and of the conversation shown in its place, where ⌘F finds.
const KEYS: &str = "Terminal";
const CONVERSATION_KEYS: &str = "TerminalConversation";
/// How far a terminal's grid is inside its frame when that is a pane of glass.
const GRID_IN_GLASS: f32 = 14.0;

gpui::actions!(terminal_view, [Find]);

pub fn bindings() -> Vec<gpui::KeyBinding> {
    // Off a Mac a terminal's program has Control with F, as in every terminal there.
    let grid = if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "cmd-shift-f"
    };
    vec![
        gpui::KeyBinding::new(grid, Find, Some(KEYS)),
        gpui::KeyBinding::new("cmd-f", Find, Some(CONVERSATION_KEYS)),
    ]
}

pub struct Terminal {
    focus: FocusHandle,
    frame: Bounds<Pixels>,
    /// The terminal file shown: `None` for the tab's open file, or a tiled terminal's id.
    file: Option<String>,
    /// `NR_NO_TERMINAL` disables the terminal, for comparing against a run without one.
    enabled: bool,
    /// The terminal font's cell, and the pixels per point it was measured at.
    cell: Option<((f32, u64), NrTerminalCell)>,
    /// The view as last sent to the core; `None` before the core shows the session.
    attached: Option<NrTerminalView>,
    /// The core's number for this terminal, used to detach it (`nr_terminal_detach`).
    shown: u64,
    /// The focus state last sent to the core.
    focused: Option<bool>,
    /// Text an input method is composing, such as a dead key awaiting its letter or kana before
    /// kanji conversion. The core draws it at the cursor.
    marked: String,
    /// The button held over the terminal; moves while it is held are drags.
    held: Option<MouseButton>,
    /// The redraw due when the cursor's blink turns.
    blink: Option<Task<()>>,
    /// The session's conversation, when it shows in place of the grid.
    conversation: conversation::Shown,
    /// The find field over the grid (⌘F).
    finder: find::Finder,
    /// A press opened a link, so its release is not the terminal's either.
    opened_link: bool,
    /// Whether the pointer rests on the button that opens a table of the conversation as a sheet,
    /// which is then told what it does.
    on_sheet: bool,
    /// A press where the pointer is opens a link, so it shows a pointing hand.
    over_link: bool,
    _message: [gpui::Subscription; 6],
}

impl Terminal {
    /// The terminal for the tab's open file.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::showing(None, window, cx)
    }

    /// The terminal for file `id`, as one of several tiles.
    pub fn tile(id: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::showing(Some(id.to_owned()), window, cx)
    }

    fn showing(file: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |terminal, window, cx| {
            terminal.unmark(window, cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        // Redraw when a terminal has something new to show (the core keeps only the first
        // watcher).
        nr_terminal_watch_frames(frame_changed);
        let blinks = !nr_script_run().scripted;
        let conversation = conversation::Shown::new(blinks, window, cx);
        let finder = find::Finder::new(blinks, window, cx);
        let message = [
            cx.subscribe_in(conversation.message(), window, Self::message_key),
            cx.subscribe_in(conversation.message(), window, Self::message_typed),
            cx.subscribe_in(conversation.finder(), window, Self::find_key),
            cx.subscribe_in(conversation.finder(), window, Self::find_typed),
            cx.subscribe_in(finder.field(), window, Self::grid_find_key),
            cx.subscribe_in(finder.field(), window, Self::grid_find_typed),
        ];
        Self {
            focus,
            frame: Bounds::default(),
            file,
            enabled: nr_script_run().terminal,
            cell: None,
            attached: None,
            shown: 0,
            focused: None,
            marked: String::new(),
            held: None,
            blink: None,
            conversation,
            finder,
            opened_link: false,
            on_sheet: false,
            over_link: false,
            _message: message,
        }
    }

    /// Sets the tile's window frame.
    pub fn set_frame(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    /// The terminal's focus handle.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// What has the keys here, as a check reads it: the terminal, or the message box of its
    /// conversation.
    pub fn has_keys(&self, window: &Window) -> Option<&'static str> {
        if self.focus.is_focused(window) {
            Some("TerminalView")
        } else if self.conversation.typing().is_focused(window) {
            Some("MessageBox")
        } else if self.conversation.finds(window) || self.finder.has_keys(window) {
            Some("FindField")
        } else {
            None
        }
    }

    /// The terminal font's cell at the window's scale, measured once per scale and font.
    fn cell(&mut self, window: &Window) -> NrTerminalCell {
        let scale = window.scale_factor();
        let of = (scale, northroom_core::text::typeface::epoch());
        if let Some((measured, cell)) = self.cell
            && measured == of
        {
            return cell;
        }
        let cell = measure_cell(window, scale);
        self.cell = Some((of, cell));
        cell
    }

    /// Shows the terminal's session in `view` and keeps the core's number for it.
    fn attach(&mut self, view: NrTerminalView) {
        self.shown = match &self.file {
            None => nr_terminal_attach(view),
            Some(id) => {
                let id = kit::core::c(id);
                // SAFETY: the id is NUL-terminated.
                unsafe { nr_terminal_attach_file(id.as_ptr(), view) }
            }
        };
    }

    /// Sends the core the view, or its new size, once the terminal is placed. Called while
    /// drawing, so the grid changes at most once a frame.
    fn sync(&mut self, window: &mut Window) {
        let grid = self.grid();
        if !self.enabled || grid.size.width <= px(1.0) || grid.size.height <= px(1.0) {
            return;
        }
        let scale = window.scale_factor();
        let pixels = |length: Pixels| (f32::from(length) * scale).max(1.0) as u32;
        let view = NrTerminalView {
            width: pixels(grid.size.width),
            height: pixels(grid.size.height),
            cell: self.cell(window),
        };
        match self.attached {
            Some(was) if was == view => {}
            Some(_) => nr_terminal_resize(self.shown, view),
            None => self.attach(view),
        }
        self.attached = Some(view);
    }

    /// Where the grid is: the whole frame, or inside its pane of glass over a skin's scene.
    fn grid(&self) -> Bounds<Pixels> {
        if kit::scene::live() {
            self.frame.inset(px(GRID_IN_GLASS))
        } else {
            self.frame
        }
    }

    /// Draws the session's conversation at `bounds` when it shows as one, else the core's
    /// frame of the grid, and has the window drawn again when the cursor's blink turns. The
    /// theme background shows until the session has a frame.
    fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        hitbox: &gpui::Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let showed = self.conversation.shows();
        let shows = self
            .conversation
            .paint(self.shown, bounds, hitbox, window, cx);
        self.keys_follow(shows, window, cx);
        // The message box comes with the conversation, and goes with it; the button that goes
        // to the end comes as the view leaves the end.
        if shows != showed || (shows && self.conversation.latest_changed(self.shown)) {
            cx.notify();
        }
        if shows {
            self.blink_after(self.conversation.again_in_ms(), cx);
            return;
        }
        window.set_cursor_style(self.pointer_style(), hitbox);
        kit::scene::stand(window, bounds);
        let bounds = self.grid();
        let mut lent: NrTerminalFrame = kit::core::zeroed();
        // SAFETY: storage for one frame.
        let drawn = self.attached.is_some() && unsafe { nr_terminal_frame(self.shown, &mut lent) };
        if !drawn {
            kit::draw::fill(window, bounds, kit::theme::color(kit::theme::Token::Sheet));
            return;
        }
        kit::draw::fill(window, bounds, kit::theme::shown(&lent.background));
        let cell = self.cell(window);
        // SAFETY: the core lends `count` pieces until its next `nr_terminal_frame`.
        let pieces = unsafe { std::slice::from_raw_parts(lent.pieces, lent.count) };
        // Text runs name cells, fills name pixels. Leave both on the protected ground.
        if lent.background.alpha < 1.0 {
            let ink = drawn_to(
                pieces,
                lent.blinking_cursor,
                cell.width,
                window.scale_factor(),
            );
            kit::backdrop::open(window, bounds, ink);
        }
        let text = kit::core::text(&lent.text);
        let placed = Placed {
            origin: bounds.origin,
            scale: window.scale_factor(),
            cell_width: cell.width,
        };
        for piece in pieces {
            match piece.kind {
                NrTerminalPieceKind::Fill => placed.fill(piece, window),
                NrTerminalPieceKind::Text => placed.text(piece, &text, window, cx),
            }
        }
        self.blink_after(lent.redraw_after_ms, cx);
    }

    /// The pointer over the grid: a hand where a press opens a link, else the text beam.
    fn pointer_style(&self) -> CursorStyle {
        if self.over_link {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        }
    }

    /// Draws again in `milliseconds`: for the cursor's blink, or while the conversation shows
    /// for the gap check's line, which shows once the person has stopped typing. 0 for no
    /// redraw.
    fn blink_after(&mut self, milliseconds: u32, cx: &mut Context<Self>) {
        if milliseconds == 0 {
            self.blink = None;
            return;
        }
        let wait = Duration::from_millis(u64::from(milliseconds));
        self.blink = Some(cx.spawn(async move |terminal, cx| {
            cx.background_executor().timer(wait).await;
            let _ = terminal.update(cx, |_, cx| cx.notify());
        }));
    }

    /// The keys go where what shows takes them: to the message box while the conversation
    /// shows, and back to the terminal when it does again.
    fn keys_follow(&self, shows: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (from, to) = match shows {
            true => (&self.focus, self.conversation.typing()),
            false => (self.conversation.typing(), &self.focus),
        };
        if from.is_focused(window) {
            let to = to.clone();
            window.defer(cx, move |window, cx| window.focus(&to, cx));
        }
    }

    /// Return in the message box says what is typed there to the agent; Escape goes to the
    /// agent, which stops what it does. While a receipt waits on the person and the box is
    /// empty, Return approves it and Escape sends it back (`Shown::returned`, `Shown::escaped`).
    fn message_key(
        &mut self,
        _: &gpui::Entity<Field>,
        key: &FieldKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = match key {
            // While the person is heard, Return ends listening, and what they said is said
            // once it is written down; Escape drops it. Neither stops the agent.
            FieldKey::Return if conversation::Shown::end_dictation(self.shown) => true,
            FieldKey::Escape if conversation::Shown::cancel_dictation(self.shown) => true,
            FieldKey::Return => {
                let said = self.conversation.returned(self.shown, cx);
                self.follow(said, window, cx)
            }
            // Escape puts the list of commands away, sends back a receipt that waits on the
            // person, and with neither goes to the agent.
            FieldKey::Escape => self.conversation.escaped(self.shown, cx),
            FieldKey::Tab => self.conversation.complete(self.shown, cx),
            // As in the agents' own programs, Shift-Tab goes to the agent's next mode.
            FieldKey::BackTab => conversation::Shown::next_mode(self.shown),
        };
        if changed {
            cx.notify();
        }
    }

    /// Does what saying what is in the message box, or a press, asked for: the person picks
    /// the files to attach. True when what is drawn changed.
    fn follow(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match said {
            Said::Nothing => false,
            Said::Changed => true,
            Said::PicksFiles => {
                self.pick_files(window, cx);
                true
            }
        }
    }

    /// Asks the person which files go with the next thing said, with the system's file
    /// picker, and attaches those they pick.
    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            // Where the system's picker takes only one or the other, it is files.
            directories: cx.can_select_mixed_files_and_dirs(),
            multiple: true,
            prompt: Some(conversation::Shown::picks_files_with().into()),
        });
        cx.spawn_in(window, async move |terminal, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = terminal.update(cx, |terminal, cx| {
                if conversation::Shown::attach(terminal.shown, &paths) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The pointer came over a button of the message box, or left it: it is drawn so, and
    /// the one the pointer rests on says what it does.
    fn hover(&mut self, control: Control, over: bool, cx: &mut Context<Self>) {
        if self.conversation.over(control, over) {
            cx.notify();
        }
        let hint = self.conversation.pointed();
        let hint = hint.and_then(|control| self.conversation.hint(control, self.frame));
        cx.emit(Ask::Tooltip(hint));
    }

    /// The button that lists what the message box takes was pressed, which is not a press
    /// on the box under it. The keys go to the box, where the list is stepped through.
    fn press_lists(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.conversation.press_lists();
        self.pressed_control(window, cx);
    }

    /// The line over the message box was pressed: the gap check's sentence is added to what
    /// is typed, or the editing of something said ends, and the keys stay with the box.
    fn press_gap(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.conversation.press_line(self.shown, cx);
        self.pressed_control(window, cx);
    }

    /// The word in the message box at `word` that says `which` of what the agent is set to was
    /// pressed: a menu over the box lists what else it could be. The second press of two in a row
    /// opens none: the first may have been on the button that goes as it is pressed.
    fn press_options(
        &mut self,
        (which, word): (Which, Bounds<Pixels>),
        press: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let number = self.shown;
        let pressed = &mut self.conversation;
        let opens = (press.click_count <= 1)
            .then(|| pressed.press_options(number, which, self.frame, cx))
            .flatten();
        if let Some((menu, top)) = opens {
            let screen = cx.entity();
            let run: Run = Rc::new(move |entry, _, cx| {
                if conversation_option_picked(number, &entry.id) {
                    screen.update(cx, |_, cx| cx.notify());
                }
            });
            cx.emit(options::opens(menu, word, top, run));
        }
        self.pressed_control(window, cx);
    }

    /// The button that says what is in the message box, or stops the agent, was pressed.
    /// The second press of two in a row asks nothing more: the first said what was in the
    /// box, and the button it left is the one that stops the agent.
    fn press_sends(&mut self, press: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if press.click_count <= 1 {
            let said = self.conversation.press_sends(self.shown, cx);
            self.follow(said, window, cx);
        }
        self.pressed_control(window, cx);
    }

    /// A button of the message box was pressed: the press is not the box's, the keys stay
    /// with the box, and what the button said it does is said no more.
    fn pressed_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(self.conversation.typing(), cx);
        window.prevent_default();
        cx.stop_propagation();
        cx.emit(Ask::Tooltip(None));
        cx.notify();
    }

    /// A button of the message box at `square`, named `name`: a press on it is not the
    /// box's, and the pointer over it is told what it does.
    fn control(
        name: &'static str,
        control: Control,
        square: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        kit::controls::placed(name, cx.entity_id(), square)
            .occlude()
            .cursor_pointer()
            .on_hover(cx.listener(move |terminal, over: &bool, _, cx| {
                terminal.hover(control, *over, cx);
            }))
    }

    /// The microphone's key in the message box: ⌥Space on a Mac, Control-Shift-Space
    /// elsewhere (the core's `dictation::KEY` names it for the person). Down, it is a press
    /// on the microphone, and it is not the box's to type.
    fn microphone_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !microphone::is_key(&event.keystroke) || !self.conversation.typing().is_focused(window) {
            return;
        }
        self.conversation.key_microphone(self.shown);
        cx.notify();
        cx.stop_propagation();
    }

    /// The key came up: a press held to talk ends there.
    fn microphone_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" && self.conversation.key_microphone_up(self.shown) {
            cx.notify();
        }
    }

    /// The pointer pressed the microphone, which is not a press on the box under it.
    fn press_microphone(
        &mut self,
        press: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        conversation::Shown::press_microphone(self.shown, press);
        window.prevent_default();
        cx.stop_propagation();
        cx.emit(Ask::Tooltip(None));
        cx.notify();
    }

    /// That press was let go, over the microphone or away from it.
    fn release_microphone(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        conversation::Shown::release_microphone(self.shown);
        cx.notify();
    }

    /// What is typed in the message box changed: it is kept as the draft, and the list of
    /// commands over it follows. What the box holds now counts, not what it held as it
    /// told (`Shown::message_changed`).
    fn message_typed(
        &mut self,
        _: &gpui::Entity<Field>,
        _: &FieldTyped,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.conversation.message_changed(self.shown, cx);
        cx.notify();
    }

    /// Up in the find field shows the match before; in the message box it lights the
    /// command or choice before, or puts in what the person said before (`Shown::up`), and
    /// is not the box's then.
    fn list_up(&mut self, _: &FieldUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.conversation.finds(window) {
            self.conversation.find_next(self.shown, true, cx);
        } else if !self.conversation.up(self.shown, cx) {
            return;
        }
        cx.notify();
        cx.stop_propagation();
    }

    /// Down the same, the other way.
    fn list_down(&mut self, _: &FieldDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.conversation.finds(window) {
            self.conversation.find_next(self.shown, false, cx);
        } else if !self.conversation.down(self.shown, cx) {
            return;
        }
        cx.notify();
        cx.stop_propagation();
    }

    /// ⌘F: the find field over the conversation, or over the grid, opens or takes the keys
    /// again.
    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if self.conversation.shows() {
            self.conversation.open_find(window, cx);
        } else {
            self.finder.open(self.shown, window, cx);
        }
        cx.notify();
    }

    /// What is typed in the grid's find field changed: it is found.
    fn grid_find_typed(
        &mut self,
        _: &gpui::Entity<Field>,
        typed: &FieldTyped,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finder.find(self.shown, &typed.0, cx);
    }

    /// Return in the grid's find field shows the match before the one shown; Escape closes
    /// it and gives the keys back to the terminal.
    fn grid_find_key(
        &mut self,
        _: &gpui::Entity<Field>,
        key: &FieldKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            FieldKey::Return => self.finder.find_next(self.shown, true, cx),
            FieldKey::Escape => {
                self.finder.close(self.shown);
                window.focus(&self.focus, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    /// ⇧Return or Down in the grid's find field shows the match after the one shown, Up the one
    /// before. Anywhere else the key is the next listener's.
    fn grid_find_step(&mut self, older: bool, window: &Window, cx: &mut Context<Self>) {
        if !self.finder.has_keys(window) {
            cx.propagate();
            return;
        }
        self.finder.find_next(self.shown, older, cx);
        cx.notify();
    }

    fn grid_find_newer(&mut self, _: &FieldNewLine, window: &mut Window, cx: &mut Context<Self>) {
        self.grid_find_step(false, window, cx);
    }

    fn grid_find_up(&mut self, _: &FieldUp, window: &mut Window, cx: &mut Context<Self>) {
        self.grid_find_step(true, window, cx);
    }

    fn grid_find_down(&mut self, _: &FieldDown, window: &mut Window, cx: &mut Context<Self>) {
        self.grid_find_step(false, window, cx);
    }

    /// What is typed in the find field changed: it is found.
    fn find_typed(
        &mut self,
        _: &gpui::Entity<Field>,
        typed: &FieldTyped,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.conversation.find(self.shown, &typed.0, cx);
        cx.notify();
    }

    /// Return in the find field shows the match before the one shown; Escape closes it.
    fn find_key(
        &mut self,
        _: &gpui::Entity<Field>,
        key: &FieldKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            FieldKey::Return => self.conversation.find_next(self.shown, true, cx),
            FieldKey::Escape => self.conversation.close_find(self.shown, window, cx),
            FieldKey::Tab | FieldKey::BackTab => return,
        }
        cx.notify();
    }

    /// ⇧Return in the find field shows the match after the one shown, and starts no line.
    fn find_newer(&mut self, _: &FieldNewLine, window: &mut Window, cx: &mut Context<Self>) {
        if self.conversation.finds(window) {
            self.conversation.find_next(self.shown, false, cx);
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// The button that goes to the conversation's end was pressed, which is not a press on
    /// the conversation under it.
    fn press_latest(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        conversation::Shown::to_latest(self.shown);
        self.pressed_control(window, cx);
    }

    /// Paste in the message box with files or a picture on the clipboard: they are attached
    /// to the next thing said. Words are the message box's to paste.
    fn paste_said(&mut self, _: &FieldPaste, _: &mut Window, cx: &mut Context<Self>) {
        let files = kit::platform::read_clipboard_files(cx);
        let attached = if !files.is_empty() {
            conversation::Shown::attach(self.shown, &files)
        } else {
            kit::platform::clipboard_picture(cx).is_some_and(|(bytes, ending)| {
                conversation::Shown::attach_picture(self.shown, &bytes, ending)
            })
        };
        if attached {
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// The terminal is focused when it or its message box has the keys and its window is the
    /// key window: a conversation read is a session watched.
    fn sync_focus(&mut self, window: &Window) {
        if self.attached.is_none() {
            return;
        }
        let keys = self.focus.is_focused(window) || self.conversation.typing().is_focused(window);
        let focused = keys && window.is_window_active();
        if self.focused != Some(focused) {
            self.focused = Some(focused);
            nr_terminal_focus(self.shown, focused);
        }
    }

    // MARK: Keys

    /// Whether a key goes to the terminal's program: one the message box or a find field
    /// leaves is not the terminal's.
    fn takes_keys(&self, window: &Window) -> bool {
        !self.conversation.shows() && self.focus.is_focused(window)
    }

    fn send(&self, text: &str) {
        // SAFETY: `text`'s bytes.
        unsafe { nr_terminal_input(self.shown, text.as_ptr(), text.len()) };
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_keys(window) {
            return;
        }
        // Its program has the keyboard as it is.
        let keystroke = &Keystroke {
            modifiers: kit::keys::as_is(&event.keystroke.modifiers),
            ..event.keystroke.clone()
        };
        let held = keystroke.modifiers;
        // The terminal handles clipboard commands: ⌘C, ⌘V and ⌘A on macOS; Control-Shift-C,
        // -V and -A elsewhere, as Windows and Linux terminals do (Control-C goes to the
        // program).
        if clipboard_held(&held) && self.clipboard_command(&keystroke.key, cx) {
            cx.stop_propagation();
            return;
        }
        // ⌘ belongs to the menu bar; the Windows or Super key to the system.
        if held.platform {
            return;
        }
        // While composing, every key goes to the input method.
        if !self.marked.is_empty() {
            return;
        }
        // The core sends keys with no character (except Space) as themselves.
        if nr_terminal_key(self.shown, kit::keys::press(keystroke)) {
            cx.stop_propagation();
            return;
        }
        // Control, or Option as Meta, with a character: the core sends the key
        // (`terminal::input::held_character`).
        if held.control || held.alt {
            let typed = kit::core::c(keystroke.key_char.as_deref().unwrap_or(""));
            let plain = kit::core::c(&plain(keystroke));
            let layout = kit::core::c(&keyboard_layout());
            // SAFETY: NUL-terminated strings.
            if unsafe {
                nr_terminal_held_key(
                    self.shown,
                    layout.as_ptr(),
                    typed.as_ptr(),
                    plain.as_ptr(),
                    kit::keys::held(&held),
                )
            } {
                cx.stop_propagation();
            }
        }
        // Everything else is text, composed by the input system (`replace_text_in_range`).
    }

    /// Runs the clipboard command for `key` (`c`, `v` or `a`). Returns whether `key` was one.
    fn clipboard_command(&self, key: &str, cx: &mut Context<Self>) -> bool {
        match key {
            "c" => self.copy_selection(cx),
            "v" => self.paste_clipboard(cx),
            "a" => nr_terminal_select_all(self.shown),
            _ => return false,
        }
        true
    }

    fn copy_selection(&self, cx: &mut Context<Self>) {
        let copied = kit::core::text(&nr_terminal_copy(self.shown));
        if !copied.is_empty() {
            write_clipboard(&copied, cx);
        }
    }

    fn paste_clipboard(&self, cx: &mut Context<Self>) {
        if let Some(pasted) = read_clipboard(cx) {
            // SAFETY: the text's bytes.
            unsafe { nr_terminal_paste(self.shown, pasted.as_ptr(), pasted.len()) };
        }
    }

    /// Passes files dropped from outside the app (a screenshot thumbnail, Finder files) to the
    /// program as paths, as terminals do, and focuses the terminal for the text that follows.
    fn drop_files(
        &mut self,
        dropped: &gpui::ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Under a conversation they are attached to the next thing said, in its message box.
        if self.conversation.shows() {
            if conversation::Shown::attach(self.shown, dropped.paths()) {
                window.focus(self.conversation.typing(), cx);
                cx.notify();
            }
            return;
        }
        let paths: Vec<String> = dropped
            .paths()
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let paths = kit::core::c(&paths.join("\n"));
        // SAFETY: a NUL-terminated list.
        if unsafe { nr_terminal_drop(self.shown, paths.as_ptr()) } {
            window.focus(&self.focus, cx);
        }
    }

    /// Passes drive files dragged from the window and dropped on the terminal to the program the
    /// same way. True when a drag ended here.
    fn drop_carried(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = chip::end() else {
            return false;
        };
        if self.conversation.shows() {
            // The press that took them up gave the list the keys, which would rename a file there.
            if conversation::Shown::refer(self.shown, &drag.ids) {
                window.focus(self.conversation.typing(), cx);
            }
            window.refresh();
            return true;
        }
        let ids = kit::core::c(&drag.ids.join("\n"));
        // SAFETY: a NUL-terminated list.
        if unsafe { nr_terminal_refer(self.shown, ids.as_ptr()) } {
            window.focus(&self.focus, cx);
        }
        window.refresh();
        true
    }

    fn compose(&self, text: &str) {
        if self.attached.is_some() {
            // SAFETY: the text's bytes.
            unsafe { nr_terminal_compose(self.shown, text.as_ptr(), text.len()) };
        }
    }

    fn unmark(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if !self.marked.is_empty() {
            self.marked.clear();
            self.compose("");
        }
    }

    // MARK: Mouse and wheel

    /// Converts a window point to layer pixels from the top-left, as the core expects.
    fn pixel(&self, at: Point<Pixels>, window: &Window) -> (f32, f32) {
        let scale = window.scale_factor();
        let grid = self.grid();
        (
            f32::from(at.x - grid.origin.x) * scale,
            f32::from(at.y - grid.origin.y) * scale,
        )
    }

    fn mouse(
        &self,
        action: NrMouseAction,
        button: MouseButton,
        at: Point<Pixels>,
        clicks: usize,
        held: &Modifiers,
        window: &Window,
    ) {
        let button = match button {
            MouseButton::Right => NrMouseButton::Right,
            MouseButton::Middle => NrMouseButton::Middle,
            _ => NrMouseButton::Left,
        };
        let (x, y) = self.pixel(at, window);
        nr_terminal_mouse(
            self.shown,
            action,
            button,
            x,
            y,
            clicks.max(1) as u32,
            held_there(held),
        );
    }

    /// The left button went down on the conversation: on its scrollbar, or selecting begins.
    fn press_conversation(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        let said = self.conversation.pressed(self.shown, event, cx);
        if self.follow(said, window, cx) {
            cx.notify();
        }
    }

    /// The left button came up: a press on the conversation that selected nothing opens the
    /// link, the file's name, the table as a sheet, the picture or film, or the agent's steps it was on, or presses
    /// the receipt's button.
    fn release_conversation(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        use northroom_core::sessions::conversation::ffi::Pressed;
        if event.button != MouseButton::Left {
            return;
        }
        match self.conversation.released(self.shown, event.position, cx) {
            Pressed::Nothing => {}
            Pressed::Changed | Pressed::SendBack(_) => cx.notify(),
            Pressed::Opened => {
                self.on_sheet = false;
                cx.emit(Ask::Tooltip(None));
                cx.emit(Ask::Changed);
            }
            Pressed::Notice { title, detail } => cx.emit(Ask::Said(kit::lists::rename::Said {
                effect: NrEffect::Toast,
                text: title.to_owned(),
                detail,
            })),
            Pressed::Looks(picture) => {
                cx.emit(Ask::Tooltip(None));
                cx.emit(Ask::Look(picture));
            }
            Pressed::Address(address) => {
                if kit::platform::follow_address(&address, event.modifiers.alt, cx) {
                    cx.emit(Ask::Changed);
                }
            }
        }
    }

    /// Copy while the conversation shows and the message box has nothing selected: what is
    /// selected of the conversation.
    fn copy_said(&mut self, _: &FieldCopy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(copied) = conversation::Shown::copied(self.shown) {
            write_clipboard(&copied, cx);
        }
    }

    /// Select All while the conversation shows and the message box is empty: all of it.
    fn select_said(&mut self, _: &FieldSelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if conversation::Shown::select_all(self.shown) {
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.conversation.shows() {
            // A press on the find field is the field's, and it keeps the keys.
            if self.conversation.over_find(event.position) {
                return;
            }
            // The keys stay with the message box, wherever the press is.
            window.focus(self.conversation.typing(), cx);
            if event.button == MouseButton::Right {
                self.right_click_said(event.position, window, cx);
                return;
            }
            self.press_conversation(event, window, cx);
            return;
        }
        // A press on the find field is the field's.
        if self.finder.over(event.position) {
            return;
        }
        window.focus(&self.focus, cx);
        if self.open_link(event, window, cx) || self.right_click_grid(event, window, cx) {
            return;
        }
        self.held = Some(event.button);
        self.mouse(
            NrMouseAction::Pressed,
            event.button,
            event.position,
            event.click_count,
            &event.modifiers,
            window,
        );
    }

    /// A right click at window point `at` while the conversation shows opens the menu of what it
    /// is on: the message box, a picture, or what was said.
    fn right_click_said(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (number, frame) = (self.shown, self.frame);
        if self.conversation.over_message(number, frame, at, cx) {
            let message = self.conversation.message().clone();
            message.update(cx, |field, cx| field.right_press_beside(at, window, cx));
            return;
        }
        if let Some(path) = self.conversation.picture_at(number, at) {
            kit::text_menu::open_picture(path, at, window, cx);
            return;
        }
        let Some((text, on)) = self.conversation.right_pressed(number, at, cx) else {
            return;
        };
        cx.notify();
        // The message box has the keys, so what the menu does here is not sent to them.
        let screen = cx.weak_entity();
        let menu = menu_text(text_menu::as_it_stands(text, &on, cx));
        let run: Run = Rc::new(move |entry, window, cx| {
            let _ = screen.update(cx, |screen, cx| match entry.role {
                Role::Copy => screen.copy_said(&FieldCopy, window, cx),
                Role::SelectAll => screen.select_said(&FieldSelectAll, window, cx),
                _ => {
                    text_menu::choose(entry, &on, window, cx);
                }
            });
        });
        text_menu::show(menu, at, run, window, cx);
    }

    /// A right click on the grid opens its text's menu. False when it is not one, or a program
    /// that tracks the mouse takes it.
    fn right_click_grid(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let pixel = self.pixel(event.position, window);
        let held = held_there(&event.modifiers);
        if event.button != MouseButton::Right || !terminal_press_for_menu(self.shown, pixel, held) {
            return false;
        }
        let text = text_menu::Text {
            selected: !kit::core::text(&nr_terminal_copy(self.shown)).is_empty(),
            takes: Takes::Pasted,
            all: true,
            ..text_menu::Text::default()
        };
        let link = terminal_address_at(self.shown, pixel);
        text_menu::open(text, text_menu::On::text(event.position, link), window, cx);
        true
    }

    /// A single left press with ⌘ held (Control elsewhere) on a link, an address or a path
    /// that exists opens it: a file in a tab, an address in the default browser, or with ⌥ also
    /// held in the other (`follow_address`). True when it opened something, so neither the press
    /// nor its release is the terminal's.
    fn open_link(
        &mut self,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.button != MouseButton::Left || event.click_count != 1 {
            return false;
        }
        let held = held_there(&event.modifiers);
        match terminal_open_link(self.shown, self.pixel(event.position, window), held) {
            Opened::Nothing => return false,
            Opened::File => cx.emit(Ask::Changed),
            Opened::Address(address) => {
                if kit::platform::follow_address(&address, event.modifiers.alt, cx) {
                    cx.emit(Ask::Changed);
                }
            }
        }
        self.opened_link = true;
        true
    }

    /// Tells the core where the pointer is over the grid (`None` off it) and which keys are
    /// held, so the link under it is underlined while ⌘ is; the pointer is a hand over one.
    fn point(
        &mut self,
        at: Option<Point<Pixels>>,
        held: &Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let at = at.map(|at| self.pixel(at, window));
        let over_link = terminal_point(self.shown, at, held_there(held));
        if std::mem::replace(&mut self.over_link, over_link) != over_link {
            cx.notify();
        }
    }

    /// ⌘ went down or up: the link under a pointer that has not moved is underlined, or not.
    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        over: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.conversation.shows() || self.attached.is_none() {
            return;
        }
        let at = over.then(|| window.mouse_position());
        self.point(at, &event.modifiers, window, cx);
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        over: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.conversation.shows() {
            if self.conversation.moved(self.shown, event.position) {
                cx.notify();
            }
            let hint = self.conversation.sheet_hint(self.shown);
            if hint.is_some() != std::mem::replace(&mut self.on_sheet, hint.is_some()) {
                cx.emit(Ask::Tooltip(hint));
            }
            return;
        }
        if self.attached.is_some() && self.held.is_none() {
            let at = over.then_some(event.position);
            self.point(at, &event.modifiers, window, cx);
        }
        if let (Some(button), Some(pressed)) = (self.held, event.pressed_button)
            && button == pressed
        {
            self.mouse(
                NrMouseAction::Dragged,
                button,
                event.position,
                1,
                &event.modifiers,
                window,
            );
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &Window) {
        if std::mem::take(&mut self.opened_link) {
            return;
        }
        if self.held.take() == Some(event.button) {
            self.mouse(
                NrMouseAction::Released,
                event.button,
                event.position,
                event.click_count,
                &event.modifiers,
                window,
            );
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        if self.conversation.shows() {
            if self.conversation.wheel(self.shown, event) {
                cx.notify();
            }
            return;
        }
        let (x, y) = self.pixel(event.position, window);
        // A trackpad reports points; a wheel reports notches.
        let (delta, precise) = match event.delta {
            ScrollDelta::Pixels(delta) => (f64::from(f32::from(delta.y)), true),
            ScrollDelta::Lines(delta) => (f64::from(delta.y), false),
        };
        nr_terminal_wheel(
            self.shown,
            delta,
            precise,
            f64::from(window.scale_factor()),
            x,
            y,
            held_there(&event.modifiers),
        );
    }

    /// Registers pointer handlers: presses and wheel over the terminal, and drags it started
    /// anywhere in the window.
    /// A button released anywhere in the window: drive files carried here and released over the
    /// terminal (`over`) are dropped on it; otherwise it ends the terminal's press.
    fn button_up(
        &mut self,
        event: &MouseUpEvent,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dropped = event.button == MouseButton::Left && over && self.drop_carried(window, cx);
        self.release_conversation(event, cx);
        if !dropped {
            self.mouse_up(event, window);
        }
    }

    fn listen(&self, hitbox: &gpui::Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let (terminal, over) = (cx.entity(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.is_hovered(window) {
                terminal.update(cx, |terminal, cx| terminal.mouse_down(event, window, cx));
            }
        });
        let (terminal, over) = (cx.entity(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let over = over.is_hovered(window);
                terminal.update(cx, |terminal, cx| {
                    terminal.mouse_move(event, over, window, cx)
                });
            }
        });
        let (terminal, over) = (cx.entity(), hitbox.clone());
        window.on_modifiers_changed(move |event: &ModifiersChangedEvent, window, cx| {
            let over = over.is_hovered(window);
            terminal.update(cx, |terminal, cx| {
                terminal.modifiers_changed(event, over, window, cx)
            });
        });
        let (terminal, over) = (cx.entity(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let over = over.is_hovered(window);
                terminal.update(cx, |terminal, cx| {
                    terminal.button_up(event, over, window, cx)
                });
            }
        });
        let (terminal, over) = (cx.entity(), hitbox.clone());
        // A scroll right after typing in the message box is still the pointer's (`scrolls`).
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                terminal.update(cx, |terminal, cx| terminal.wheel(event, window, cx));
            }
        });
    }
}

impl Drop for Terminal {
    /// The session goes off screen with its view, unless another screen (another tab showing
    /// the same file) has taken it over.
    fn drop(&mut self) {
        conversation::Shown::put_away(self.shown);
        if self.finder.is_open() {
            self.finder.close(self.shown);
        }
        nr_terminal_detach(self.shown);
    }
}

/// The keys the app says are `held` as the core numbers them, for a program: as they are on the
/// keyboard.
fn held_there(held: &Modifiers) -> u32 {
    kit::keys::held(&kit::keys::as_is(held))
}

/// Whether the clipboard-command modifiers are held: ⌘ alone on macOS, Control and Shift
/// elsewhere.
fn clipboard_held(held: &Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        held.platform && !held.shift && !held.alt && !held.control
    } else {
        held.control && held.shift && !held.alt && !held.platform
    }
}

/// Called on the core's threads when a terminal has something new to draw; redraws the window.
extern "C" fn frame_changed() {
    kit::wake::wake();
}

// MARK: Drawing

/// The extent in points of every run, fill and cursor block, relative to the pane.
fn drawn_to(
    pieces: &[NrTerminalPiece],
    cursor: [f32; 4],
    cell: f32,
    scale: f32,
) -> gpui::Size<Pixels> {
    let [x, y, w, h] = cursor;
    let mut right = x + w;
    let mut bottom = y + h;
    for piece in pieces {
        let width = match piece.kind {
            NrTerminalPieceKind::Fill => piece.width,
            NrTerminalPieceKind::Text => cell * piece.cells as f32,
        };
        right = right.max(piece.x + width);
        bottom = bottom.max(piece.y + piece.height);
    }
    size(px((right / scale).ceil()), px((bottom / scale).ceil()))
}

/// Where a frame's pieces land: the view's origin in the window, and the core's pixels per point.
struct Placed {
    origin: Point<Pixels>,
    scale: f32,
    /// A cell's width in pixels, where each glyph of a run is set.
    cell_width: f32,
}

impl Placed {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.origin + point(px(x / self.scale), px(y / self.scale))
    }

    fn fill(&self, piece: &NrTerminalPiece, window: &mut Window) {
        let bounds = Bounds {
            origin: self.at(piece.x, piece.y),
            size: size(px(piece.width / self.scale), px(piece.height / self.scale)),
        };
        kit::draw::fill(window, bounds, kit::theme::shown(&piece.color));
    }

    /// Sets a run in the terminal font with each glyph on its cell, as Zed's terminal does.
    fn text(&self, piece: &NrTerminalPiece, text: &str, window: &mut Window, cx: &mut App) {
        let Some(run) = text.get(piece.text_from..piece.text_from + piece.text_length) else {
            return;
        };
        let style = TextRun {
            len: run.len(),
            font: terminal_font(piece.bold, piece.italic),
            color: kit::theme::shown(&piece.color),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            SharedString::from(run.to_owned()),
            px(nr_terminal_font_points()),
            &[style],
            Some(px(self.cell_width / self.scale)),
        );
        let origin = self.at(piece.x, piece.y);
        let line_height = px(piece.height / self.scale);
        if let Err(error) = line.paint(origin, line_height, TextAlign::Left, None, window, cx) {
            eprintln!("gpui\ta terminal line was not drawn: {error}");
        }
    }
}

/// The terminal font's cell at `scale` pixels per point, from GPUI's metrics of its regular
/// face, fitted to whole pixels by the core (`nr_terminal_cell`).
fn measure_cell(window: &Window, scale: f32) -> NrTerminalCell {
    let text = window.text_system();
    let font = text.resolve_font(&terminal_font(false, false));
    let points = px(nr_terminal_font_points());
    let advance = text
        .advance(font, points, 'm')
        .map_or(points * 0.6, |advance| advance.width);
    let ascent = f32::from(text.ascent(font, points));
    let descent = f32::from(text.descent(font, points)).abs();
    nr_terminal_cell(
        ascent * scale,
        descent * scale,
        f32::from(advance) * scale,
        scale,
    )
}

/// The app's packaged monospaced face, for a system with none of the terminal's families.
const PACKAGED_FAMILY: &str = "Geist Mono";

/// The families the terminal is set in, in preference order: the one the person chose for code
/// (`kit::fonts::own_code_family`), the platform terminal's own, then the app's packaged
/// monospace. GPUI takes the first that is installed.
fn terminal_families() -> Vec<String> {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    let shipped = FAMILIES.get_or_init(|| {
        platform_families()
            .into_iter()
            .chain([PACKAGED_FAMILY.to_owned()])
            .collect()
    });
    let own = kit::fonts::own_code_family().map(str::to_owned);
    own.into_iter().chain(shipped.iter().cloned()).collect()
}

/// SF Mono, the Mac terminal's face (`install_faces`), else Menlo.
#[cfg(target_os = "macos")]
fn platform_families() -> Vec<String> {
    vec!["SF Mono".to_owned(), "Menlo".to_owned()]
}

#[cfg(windows)]
fn platform_families() -> Vec<String> {
    vec!["Cascadia Mono".to_owned(), "Consolas".to_owned()]
}

/// fontconfig's monospace family (what a Linux desktop terminal uses), then the monospaced
/// families most distributions install.
#[cfg(target_os = "linux")]
fn platform_families() -> Vec<String> {
    let configured = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", "monospace"])
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|family| !family.is_empty());
    configured
        .into_iter()
        .chain(
            [
                "DejaVu Sans Mono",
                "Liberation Mono",
                "Noto Sans Mono",
                "Ubuntu Mono",
            ]
            .map(str::to_owned),
        )
        .collect()
}

/// The terminal font in one of its four faces.
fn terminal_font(bold: bool, italic: bool) -> Font {
    let mut families = terminal_families();
    Font {
        family: SharedString::from(families.remove(0)),
        features: FontFeatures::disable_ligatures(),
        fallbacks: Some(FontFallbacks(Arc::new(families))),
        weight: if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
    }
}

/// Where macOS keeps SF Mono's static faces: Terminal.app's own copies. The system's variable
/// SF Mono is a hidden face GPUI can't choose a weight of.
#[cfg(target_os = "macos")]
const SF_MONO_FACES: [&str; 4] = [
    "/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts/SF-Mono-Regular.otf",
    "/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts/SF-Mono-Bold.otf",
    "/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts/SF-Mono-RegularItalic.otf",
    "/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts/SF-Mono-BoldItalic.otf",
];

/// Gives GPUI the terminal's faces that are not installed for every app: SF Mono on a Mac.
/// Elsewhere the platform's terminal families are installed fonts.
pub fn install_faces(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        let faces: Vec<std::borrow::Cow<'static, [u8]>> = SF_MONO_FACES
            .iter()
            .filter_map(|path| std::fs::read(path).ok())
            .map(std::borrow::Cow::Owned)
            .collect();
        if faces.len() < SF_MONO_FACES.len() {
            eprintln!("gpui\tSF Mono is missing faces; the terminal falls back to Menlo");
        }
        if let Err(error) = cx.text_system().add_fonts(faces) {
            eprintln!("gpui\tSF Mono was not loaded: {error}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

/// What a key types with Shift alone: its letter, uppercase while Shift is held.
fn plain(keystroke: &Keystroke) -> String {
    if keystroke.modifiers.shift {
        keystroke.key.to_uppercase()
    } else {
        keystroke.key.clone()
    }
}

/// The keyboard layout's id, so the core can tell whether Option plus a letter is Meta on it
/// (`terminal::input::option_is_meta`).
#[cfg(target_os = "macos")]
fn keyboard_layout() -> String {
    use std::ffi::{c_char, c_void};
    type CFTypeRef = *const c_void;
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardLayoutInputSource() -> CFTypeRef;
        fn TISGetInputSourceProperty(source: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        static kTISPropertyInputSourceID: CFTypeRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(value: CFTypeRef);
        fn CFStringGetCString(
            text: CFTypeRef,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> bool;
    }
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: plain Carbon calls. The source is released, and its id belongs to it.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return String::new();
        }
        let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID);
        let mut buffer = [0 as c_char; 256];
        let read = !id.is_null()
            && CFStringGetCString(id, buffer.as_mut_ptr(), buffer.len() as isize, UTF8);
        CFRelease(source);
        if read {
            std::ffi::CStr::from_ptr(buffer.as_ptr())
                .to_string_lossy()
                .into_owned()
        } else {
            String::new()
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn keyboard_layout() -> String {
    String::new()
}

impl EventEmitter<Ask> for Terminal {}

impl Screen for Terminal {
    fn reload(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if let Some(keys) = self.has_keys(window) {
            probe.keys = keys.to_owned();
        }
    }
}

impl EntityInputHandler for Terminal {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let at = self.marked.encode_utf16().count();
        Some(UTF16Selection {
            range: at..at,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unmark(window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.unmark(window, cx);
        self.send(text);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked = text.to_owned();
        self.compose(text);
    }

    /// Places the input method's window under the terminal cursor.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let mut rect = [0.0_f32; 4];
        // SAFETY: storage for four numbers.
        if !unsafe { nr_terminal_cursor_rect(self.shown, rect.as_mut_ptr()) } {
            return None;
        }
        let scale = window.scale_factor();
        let grid = self.grid();
        Some(kit::zoom::outside(Bounds {
            origin: point(
                grid.origin.x + px(rect[0] / scale),
                grid.origin.y + px(rect[1] / scale),
            ),
            size: size(px(rect[2] / scale), px(rect[3] / scale)),
        }))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let terminal = cx.entity();
        let frame = self.frame;
        let message = self.conversation.shows().then(|| {
            self.conversation.place_message(self.shown, frame, cx);
            self.conversation.message().clone()
        });
        // The box's microphone, over the box: a press on it is not the box's.
        let microphone = message
            .as_ref()
            .and_then(|_| self.conversation.dictate(self.shown, frame, window, cx))
            .map(|square| {
                let screen = terminal.clone();
                Self::control("microphone", Control::Microphone, square, cx)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_microphone))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::release_microphone))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_microphone))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |_, (), window, cx| {
                                screen.update(cx, |screen, cx| {
                                    screen.conversation.paint_microphone(frame, window, cx);
                                });
                            },
                        )
                        .size_full(),
                    )
            });
        let dictates = microphone.is_some();
        // The gap check's line over the box, settled as the box was placed.
        let gap = message
            .as_ref()
            .and_then(|_| self.conversation.gap_square(frame))
            .map(|square| {
                let screen = terminal.clone();
                Self::control("gap", Control::Gap, square, cx)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_gap))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |_, (), window, cx| {
                                screen.update(cx, |screen, cx| {
                                    screen.conversation.paint_gap(frame, window, cx);
                                });
                            },
                        )
                        .size_full(),
                    )
            });
        // What the agent is set to, over the box: a press on a word opens its menu.
        let options = message.as_ref().map(|_| {
            let screen = terminal.clone();
            let painted = canvas(
                |_, _, _| (),
                move |_, (), window, cx| {
                    screen.update(cx, |screen, cx| {
                        screen.conversation.paint_options(frame, window, cx);
                    });
                },
            );
            let words = self.conversation.option_words(frame).into_iter();
            let words = words.map(|(which, word)| {
                let name = match which {
                    Which::Model => "model",
                    Which::Mode => "mode",
                };
                Self::control(name, Control::Options(which), word, cx).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |screen, press: &MouseDownEvent, window, cx| {
                        screen.press_options((which, word), press, window, cx);
                    }),
                )
            });
            let words: Vec<_> = words.collect();
            gpui::div()
                .child(painted.absolute().size_full())
                .children(words)
        });
        // The buttons at the box's ends, found once what was heard is in the box.
        let buttons = message.as_ref().map(|_| {
            let (lists, sends) = self.conversation.buttons(self.shown, frame, cx);
            let (left, right) = (terminal.clone(), terminal.clone());
            let lists = Self::control("lists", Control::Lists, lists, cx)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::press_lists))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |_, (), window, cx| {
                            left.update(cx, |screen, cx| {
                                screen.conversation.paint_lists(frame, window, cx);
                            });
                        },
                    )
                    .size_full(),
                );
            let sends = sends.map(|square| {
                Self::control("sends", Control::Sends, square, cx)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_sends))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |_, (), window, cx| {
                                right.update(cx, |screen, cx| {
                                    screen.conversation.paint_sends(frame, window, cx);
                                });
                            },
                        )
                        .size_full(),
                    )
            });
            std::iter::once(lists).chain(sends).collect::<Vec<_>>()
        });
        if self.conversation.left_sends() {
            cx.emit(Ask::Tooltip(None));
        }
        let finder = match message {
            Some(_) => self.conversation.place_find(frame, cx),
            None => self.finder.place(frame, cx),
        };
        // Over the conversation's bottom while the view is far from its end.
        let latest = message
            .as_ref()
            .and_then(|_| self.conversation.latest(self.shown, frame))
            .map(|disc| {
                let screen = terminal.clone();
                Self::control("latest", Control::Latest, disc, cx)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_latest))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |_, (), window, cx| {
                                screen.update(cx, |screen, cx| {
                                    screen.conversation.paint_latest(frame, window, cx);
                                });
                            },
                        )
                        .size_full(),
                    )
            });
        // What was said fades as it nears the box, one element a step for its opacity, and what
        // stands over it is drawn after.
        let steps = if message.is_some() { FADE_STEPS } else { 0 };
        let fades = (0..steps).map(|step| {
            let screen = terminal.clone();
            let paint = canvas(
                |_, _, _| (),
                move |_, (), window, cx| {
                    screen.update(cx, |screen, cx| {
                        screen.conversation.paint_fading(step, window, cx);
                    });
                },
            );
            let part = gpui::div().absolute().inset_0().opacity(faded(step));
            part.child(paint.size_full())
        });
        let fades: Vec<_> = fades.collect();
        let over = message.as_ref().map(|_| {
            let screen = terminal.clone();
            let paint = canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    screen.update(cx, |screen, cx| {
                        let number = screen.shown;
                        screen.conversation.paint_over(number, bounds, window, cx);
                    });
                },
            );
            paint.absolute().inset_0()
        });
        kit::controls::placed("terminal", cx.entity_id(), frame)
            .track_focus(&self.focus)
            .key_context(if message.is_some() {
                CONVERSATION_KEYS
            } else {
                KEYS
            })
            .on_key_down(cx.listener(Self::key_down))
            .on_drop(cx.listener(Self::drop_files))
            .on_action(cx.listener(Self::find))
            .when(message.is_none() && self.finder.is_open(), |screen| {
                screen
                    // Before the find field takes them as its own.
                    .capture_action(cx.listener(Self::grid_find_up))
                    .capture_action(cx.listener(Self::grid_find_down))
                    .capture_action(cx.listener(Self::grid_find_newer))
            })
            .when(message.is_none(), |screen| {
                screen
                    .on_action(cx.listener(|screen, _: &FieldCopy, _, cx| {
                        screen.copy_selection(cx);
                    }))
                    .on_action(cx.listener(|screen, _: &FieldPaste, _, cx| {
                        screen.paste_clipboard(cx);
                    }))
                    .on_action(cx.listener(|screen, _: &FieldSelectAll, _, _| {
                        nr_terminal_select_all(screen.shown);
                    }))
            })
            .when(message.is_some(), |screen| {
                screen
                    .on_action(cx.listener(Self::copy_said))
                    .on_action(cx.listener(Self::select_said))
                    // Before the message box takes them as its own.
                    .capture_action(cx.listener(Self::list_up))
                    .capture_action(cx.listener(Self::list_down))
                    .capture_action(cx.listener(Self::find_newer))
                    .capture_action(cx.listener(Self::paste_said))
            })
            .when(dictates, |screen| {
                screen
                    // Before the message box types it.
                    .capture_key_down(cx.listener(Self::microphone_key))
                    .on_key_up(cx.listener(Self::microphone_key_up))
            })
            .child(
                canvas(
                    move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, cx| {
                        terminal.update(cx, |screen, cx| {
                            screen.sync(window);
                            screen.sync_focus(window);
                            screen.listen(&hitbox, window, cx);
                            screen.paint(bounds, &hitbox, window, cx);
                        });
                        let focus = terminal.read(cx).focus.clone();
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, terminal.clone()),
                            cx,
                        );
                    },
                )
                .size_full(),
            )
            .children(fades)
            .children(over)
            .child(
                kit::controls::at_window_frames(frame)
                    .children(message)
                    .children(gap)
                    .children(microphone)
                    .children(buttons.into_iter().flatten())
                    .children(options)
                    .children(latest)
                    .children(finder),
            )
    }
}

// MARK: Checks

pub fn register(table: &mut Table) {
    table.answer(Route::Kind(NrScriptKind::TerminalTyping), typing);
}

/// macOS key codes for the characterless keys a check presses, by their GPUI names.
const NAMED_CODES: [(u16, &str); 15] = [
    (36, "enter"),
    (76, "enter"),
    (48, "tab"),
    (49, "space"),
    (51, "backspace"),
    (53, "escape"),
    (117, "delete"),
    (123, "left"),
    (124, "right"),
    (125, "down"),
    (126, "up"),
    (115, "home"),
    (119, "end"),
    (116, "pageup"),
    (121, "pagedown"),
];

/// `termtype`: sends `NR_TERM_TYPE`'s presses to the focused view as typed keys, through the
/// input system.
fn typing(_: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    let mut index = 0;
    loop {
        let mut press: NrScriptPress = kit::core::zeroed();
        // SAFETY: storage for one press.
        if !unsafe { nr_script_press(index, &mut press) } {
            break;
        }
        index += 1;
        let held = press.modifiers;
        let modifiers = kit::keys::as_is(&Modifiers {
            platform: held & NR_HELD_COMMAND != 0,
            control: held & NR_HELD_CONTROL != 0,
            alt: held & NR_HELD_OPTION != 0,
            shift: held & NR_HELD_SHIFT != 0,
            function: false,
        });
        let characters = kit::core::text(&press.characters);
        let plain = kit::core::text(&press.plain);
        let named = NAMED_CODES
            .iter()
            .find(|(code, _)| *code == press.code)
            .map(|(_, name)| (*name).to_owned());
        let keystroke = Keystroke {
            modifiers,
            key: named.clone().unwrap_or_else(|| plain.to_lowercase()),
            key_char: (named.is_none() || named.as_deref() == Some("space"))
                .then_some(characters)
                .filter(|typed| !typed.is_empty()),
        };
        window.draw(cx).clear(cx);
        window.dispatch_keystroke(keystroke, cx);
    }
    Answer::Done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(kind: NrTerminalPieceKind, y: f32, height: f32) -> NrTerminalPiece {
        NrTerminalPiece {
            kind,
            x: 0.0,
            y,
            width: 10.0,
            height,
            color: NrColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            },
            cells: 1,
            text_from: 0,
            text_length: 0,
            bold: false,
            italic: false,
        }
    }

    #[test]
    fn blinking_on_an_empty_line_does_not_move_the_veil() {
        let cursor = [0.0, 34.0, 10.0, 34.0];
        let block = piece(NrTerminalPieceKind::Fill, 34.0, 34.0);
        let off = drawn_to(&[], cursor, 10.0, 2.0);
        assert_eq!(off, size(px(5.0), px(34.0)));
        assert_eq!(off, drawn_to(&[block], cursor, 10.0, 2.0));
    }

    #[test]
    fn the_picture_shows_from_where_the_last_line_or_fill_ends() {
        let pieces = [
            piece(NrTerminalPieceKind::Text, 0.0, 34.0),
            // The cursor's block, a line further down, ends lowest.
            piece(NrTerminalPieceKind::Fill, 34.0, 34.0),
            piece(NrTerminalPieceKind::Text, 34.0, 30.0),
        ];
        assert_eq!(
            drawn_to(&pieces, [0.0; 4], 18.0, 2.0),
            size(px(9.0), px(34.0))
        );
        let mut run = piece(NrTerminalPieceKind::Text, 0.0, 34.0);
        run.x = 17.0;
        run.width = 0.0;
        run.cells = 5;
        assert_eq!(drawn_to(&[run], [0.0; 4], 18.0, 2.0).width, px(54.0));
        let mut fill = piece(NrTerminalPieceKind::Fill, 0.0, 34.0);
        fill.x = 91.0;
        assert_eq!(drawn_to(&[fill], [0.0; 4], 18.0, 2.0).width, px(51.0));
        assert_eq!(drawn_to(&[], [0.0; 4], 18.0, 2.0), gpui::Size::default());
    }
}
