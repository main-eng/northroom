//! The start box (`sessions::begin`): the message box at the foot of a tab that shows
//! nothing, where a conversation has its own, and where a session begins with what is said in
//! it. The window shows it while no file
//! or settings is in the tab and an agent that starts a conversation is offered
//! (`Workspace::begins`).
//!
//! The core lays the box out and says what it starts (`begin::place`, `begin::begins`). This
//! screen keeps the field, draws the agent's mark at the box's left and the button at its
//! right, and turns Return, a press on the button and a row of the mark's menu into the
//! core's `begin`. The session started shows in the tab, and its conversation says what was
//! typed here as it first shows (`conversation::Shown::take_draft`).

use super::{Ask, Screen};
use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, Focusable, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, point, px, size,
};
use kit::controls::input::{
    Changed as FieldTyped, Command as FieldCommand, Field, Ground, Keys, Placeholder, Shape,
};
use kit::lists::{Item, file_icon};
use kit::menu::Run;
use kit::nr::{NrFileKind, NrWindowLayout, nr_script_run};
use kit::theme::{CONTROL_RADIUS, Face, Token, color, mixed};
use northroom_core::board::Frame;
use northroom_core::glyph::Glyph;
use northroom_core::sessions::begin::{self, Begins, Placed};
use std::rc::Rc;

/// How far under the agent's mark its menu hangs.
const MENU_UNDER: f32 = 4.0;
/// The side of the slot the agent's mark is drawn in, as a row of the sessions list has it.
const MARK: f32 = 24.0;

/// A button of the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    /// The mark of the agent a session starts with, which lists the others.
    Agent,
    /// Starts the session, as Return does.
    Says,
}

/// Where the tab's hint, "Search ⌘K", goes while the tab shows nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hinted {
    /// The tab has no box: the tab's middle.
    Tab,
    /// The end of the box's line, in this room of the window, while the box is empty.
    Box(Frame),
    /// Nowhere: something is typed in the box, or the box is too narrow for it.
    Nowhere,
}

pub struct Begin {
    field: Entity<Field>,
    /// The tab's frame in the window while the tab shows the box.
    area: Option<Bounds<Pixels>>,
    /// What the box starts, as the core last said; none while it offers nothing.
    begins: Option<Begins>,
    /// The command of the row picked in the mark's menu, which the box starts while it is
    /// offered.
    picked: Option<String>,
    /// The button the pointer is over.
    over: Option<Control>,
    /// How many lines the widgets were told the box has.
    lines: usize,
    _events: [Subscription; 2],
}

/// `frame`, which the core gives in window points, as GPUI takes it.
fn bounds(frame: Frame) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(frame.x as f32), px(frame.y as f32)),
        size: size(px(frame.width as f32), px(frame.height as f32)),
    }
}

impl Begin {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field = Field::new("", "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Message;
            field.blinks = !nr_script_run().scripted;
            field
        });
        let events = [
            cx.subscribe_in(&field, window, Self::typed),
            cx.subscribe_in(&field, window, Self::key),
        ];
        Self {
            field,
            area: None,
            begins: None,
            picked: None,
            over: None,
            lines: 1,
            _events: events,
        }
    }

    /// Shows the box in a tab at `area`, or with none puts it away.
    pub fn show(&mut self, area: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.area != area {
            self.area = area;
            cx.notify();
        }
    }

    /// Whether the tab has the box: it is shown, and offers something to start.
    pub fn shows(&self) -> bool {
        self.area.is_some() && self.begins.is_some()
    }

    /// Where the box is in the tab at `area`, laid out for the lines typed in it.
    fn placed(&self, area: Bounds<Pixels>, cx: &App) -> Placed {
        begin::place(framed(area), self.field.read(cx).line_count())
    }

    /// How much taller the box is than with one line typed in it, in a tab at `area`.
    pub fn grows(&self, area: Bounds<Pixels>, cx: &App) -> f64 {
        let one = begin::place(framed(area), 1).frame;
        one.y - self.placed(area, cx).frame.y
    }

    /// Where the tab's hint goes (`Hinted`): in the box while it is empty, as what it takes
    /// is said there.
    pub fn hinted(&self, cx: &App) -> Hinted {
        let Some(area) = self.area.filter(|_| self.begins.is_some()) else {
            return Hinted::Tab;
        };
        if !self.field.read(cx).editing.content.is_empty() {
            return Hinted::Nowhere;
        }
        let room = self.placed(area, cx).hint;
        room.map_or(Hinted::Nowhere, Hinted::Box)
    }

    /// Gives the box the keys.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let keys = self.field.focus_handle(cx);
        window.focus(&keys, cx);
    }

    fn typed(&mut self, _: &Entity<Field>, _: &FieldTyped, _: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// Return starts the session. The other keys a dialog would take do nothing here.
    fn key(
        &mut self,
        _: &Entity<Field>,
        command: &FieldCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *command == FieldCommand::Return {
            self.start(cx);
        }
    }

    /// Starts a session with the agent the box shows, saying what is typed (`begin::begin`),
    /// and empties the box. Nothing while nothing is typed.
    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(begins) = &self.begins else {
            return;
        };
        let words = self.field.read(cx).editing.content.clone();
        if !begin::begin(&begins.command, &words) {
            return;
        }
        self.field.update(cx, |field, cx| field.set_content("", cx));
        cx.emit(Ask::Tooltip(None));
        cx.emit(Ask::Changed);
    }

    /// The row of the mark's menu that starts `command` was picked: the box starts it.
    fn pick(&mut self, command: &str, cx: &mut Context<Self>) {
        self.picked = Some(command.to_owned());
        self.read_again(cx);
    }

    /// Reads again what the box starts, and says it where the box is empty.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        let begins = begin::begins(self.picked.as_deref());
        if self.begins == begins {
            return;
        }
        let asks = begins.as_ref().map(|begins| begins.asks.clone());
        self.field.update(cx, |field, cx| {
            field.placeholder = asks.map_or(Placeholder::Nothing, Placeholder::Words);
            cx.notify();
        });
        self.begins = begins;
        cx.notify();
    }

    fn hover(&mut self, control: Control, over: bool, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        let now = over.then_some(control);
        if !over && self.over != Some(control) {
            return;
        }
        self.over = now;
        let hint = match (now, &self.begins) {
            (Some(Control::Agent), Some(begins)) => Some((at, begins.hint.clone())),
            (Some(Control::Says), Some(_)) => Some((at, begin::says_hint().to_owned())),
            _ => None,
        };
        cx.emit(Ask::Tooltip(hint));
        cx.notify();
    }

    /// A button of the box was pressed: the press is not the box's, and the keys go to the
    /// box.
    fn pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_keys(window, cx);
        window.prevent_default();
        cx.stop_propagation();
        cx.emit(Ask::Tooltip(None));
        cx.notify();
    }

    /// A press on the agent's mark lists what else the box can start, under the mark.
    fn press_agent(&mut self, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.begins.as_ref().is_some_and(|begins| begins.chooses) {
            let menu = begin::begins_menu(self.picked.as_deref());
            let screen = cx.entity();
            let run: Run = Rc::new(move |entry, _, cx| {
                if let Some(command) = begin::picked(&entry.id) {
                    screen.update(cx, |screen, cx| screen.pick(command, cx));
                }
            });
            cx.emit(Ask::Choices {
                menu,
                at: point(at.left(), at.bottom() + px(MENU_UNDER)),
                run,
            });
        }
        self.pressed(window, cx);
    }

    /// A button of the box at `square`: a press on it is not the box's, and the pointer over
    /// it is told what it does.
    fn control(
        name: &'static str,
        control: Control,
        square: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        kit::controls::placed(name, cx.entity_id(), square)
            .occlude()
            .cursor_pointer()
            .on_hover(cx.listener(move |screen, over: &bool, _, cx| {
                screen.hover(control, *over, square, cx);
            }))
    }

    /// Draws the mark of the agent the box starts in `square`, on the ground a lit button has
    /// while the pointer is over a mark that takes a press.
    fn paint_agent(&self, square: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(begins) = &self.begins else {
            return;
        };
        if begins.chooses && self.over == Some(Control::Agent) {
            kit::draw::rounded(
                window,
                square,
                mixed(Token::Foreground, 0.1),
                CONTROL_RADIUS,
            );
        }
        let side = px(MARK);
        let slot = Bounds {
            origin: square.origin
                + point(
                    (square.size.width - side) / 2.0,
                    (square.size.height - side) / 2.0,
                ),
            size: size(side, side),
        };
        let mark = Item {
            id: String::new(),
            title: String::new(),
            kind: NrFileKind::Terminal,
            glyph: None,
            use_icon: false,
            holds_files: false,
            terminal_activity: 0,
            terminal_logo: begins.logo.to_owned(),
        };
        file_icon(window, cx, &mark, slot, color(Token::Foreground));
    }

    /// Draws the button that starts the session, as a conversation's box draws the one that
    /// says what is in it: lit in the theme's call to action once something is typed, faint
    /// until then.
    fn paint_says(
        &self,
        square: Bounds<Pixels>,
        arrow: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let typed = !self.field.read(cx).editing.content.trim().is_empty();
        let (ground, ink) = if typed {
            (color(Token::Cta), color(Token::CtaForeground))
        } else {
            (mixed(Token::Foreground, 0.1), color(Token::MutedForeground))
        };
        kit::draw::rounded(window, square, ground, CONTROL_RADIUS);
        kit::icons::draw(window, cx, Glyph::ArrowUp, arrow, ink);
    }
}

impl EventEmitter<Ask> for Begin {}

impl Screen for Begin {
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read_again(cx);
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        self.show(Some(frame), cx);
    }
}

impl Render for Begin {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The widgets over the box make room for its lines, which are known once it was drawn.
        let lines = self.field.read(cx).line_count();
        if std::mem::replace(&mut self.lines, lines) != lines {
            cx.emit(Ask::Changed);
        }
        let root = div().absolute().top_0().left_0().size_full();
        let Some(area) = self.area.filter(|_| self.begins.is_some()) else {
            return root;
        };
        let placed = self.placed(area, cx);
        let (at, words) = (bounds(placed.frame), bounds(placed.words));
        self.field.update(cx, |field, cx| {
            field.shape = Shape::Wrapped {
                line_height: placed.face.1 as f32,
            };
            field.face = Face::sans(placed.face.0 as f32, 400.0);
            if field.frame != at || field.words != words {
                field.place(at, words, cx);
            }
        });
        let (agent, says, arrow) = (
            bounds(placed.agent),
            bounds(placed.says),
            bounds(placed.arrow),
        );
        let (marked, said) = (cx.entity(), cx.entity());
        let agent = Self::control("begin-agent", Control::Agent, agent, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |screen, _: &MouseDownEvent, window, cx| {
                    screen.press_agent(agent, window, cx);
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| {
                        marked.update(cx, |screen, cx| screen.paint_agent(agent, window, cx));
                    },
                )
                .size_full(),
            );
        let says = Self::control("begin-says", Control::Says, says, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|screen, press: &MouseDownEvent, window, cx| {
                    if press.click_count <= 1 {
                        screen.start(cx);
                    }
                    screen.pressed(window, cx);
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| {
                        said.update(cx, |screen, cx| {
                            screen.paint_says(says, arrow, window, cx);
                        });
                    },
                )
                .size_full(),
            );
        root.child(self.field.clone()).child(agent).child(says)
    }
}

fn framed(area: Bounds<Pixels>) -> Frame {
    Frame {
        x: f64::from(f32::from(area.origin.x)),
        y: f64::from(f32::from(area.origin.y)),
        width: f64::from(f32::from(area.size.width)),
        height: f64::from(f32::from(area.size.height)),
    }
}
