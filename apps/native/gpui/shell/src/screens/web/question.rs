//! What a web page asks the person (`web::question`), drawn over the page as a warning dialog is
//! over the window: who asks, what it says, a field when it wants words, and its buttons. It
//! takes the presses and the keys of the page alone: the address row, the other tabs and the
//! rest of the app go on. Return presses OK and Escape cancels, as in Safari.

use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Point, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, px,
};
use kit::controls::button::{Button, Look, Pressed, Words};
use kit::controls::input::{Command, Field, Ground, Keys};
use kit::controls::{Drawn, Frame as _, Line, PlacedButton, at_window_frames, placed};
use kit::nr::nr_script_run;
use kit::theme::{Face, Token, color};
use northroom_core::board::Frame;
use northroom_core::geometry::Rect;
use northroom_core::web::question::{Question, Wants, lay_out};

/// The person answered: the words typed, or any for a yes; `None` for a no, or for closing it.
pub struct Answered(pub Option<String>);

pub struct Asking {
    question: Question,
    /// The page's frame in the window, which it covers.
    page: Bounds<Pixels>,
    focus: FocusHandle,
    field: Option<Entity<Field>>,
    cancel: Entity<Button>,
    action: Entity<Button>,
    /// What is drawn of it in the window: its panel and its lines.
    panel: Bounds<Pixels>,
    lines: Vec<Line>,
    _heard: Vec<Subscription>,
}

impl EventEmitter<Answered> for Asking {}

impl Asking {
    pub fn new(question: Question, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Each has its words once it is placed.
        let button = |look| {
            let (title, icon, inset) = (String::new(), None, 0.0);
            Button::new(look, Words::Title { title, icon, inset })
        };
        let cancel = cx.new(|_| button(Look::Bordered));
        let action = cx.new(|_| button(Look::Primary));
        let mut heard = vec![
            cx.subscribe(&cancel, |asking, _, _: &Pressed, cx| {
                asking.answer(false, cx)
            }),
            cx.subscribe(&action, |asking, _, _: &Pressed, cx| {
                asking.answer(true, cx)
            }),
        ];
        let field = (question.wants == Wants::Words).then(|| {
            let field = cx.new(|cx| {
                let mut field = Field::new(&question.words, &question.given, window, cx);
                field.face = Face::sans(14.0, 400.0);
                field.ground = Ground::Dialog { wrong: false };
                field.keys = Keys::Dialog;
                field.blinks = !nr_script_run().scripted;
                field.editing.select_all();
                field
            });
            heard.push(
                cx.subscribe(&field, |asking, _, command: &Command, cx| match command {
                    Command::Return => asking.answer(true, cx),
                    Command::Escape => asking.answer(false, cx),
                    Command::Tab | Command::BackTab => {}
                }),
            );
            field
        });
        Self {
            question,
            page: Bounds::default(),
            focus: cx.focus_handle(),
            field,
            cancel,
            action,
            panel: Bounds::default(),
            lines: Vec::new(),
            _heard: heard,
        }
    }

    /// Which question it shows.
    pub fn number(&self) -> u64 {
        self.question.number
    }

    /// Where its keys go: its field, or itself when it has none.
    pub fn keys(&self, cx: &App) -> FocusHandle {
        match &self.field {
            Some(field) => field.read(cx).focus_handle(cx),
            None => self.focus.clone(),
        }
    }

    /// Places it over the page at `page` in the window.
    pub fn place(&mut self, page: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        let room = Frame {
            x: 0.0,
            y: 0.0,
            width: f64::from(f32::from(page.size.width)),
            height: f64::from(f32::from(page.size.height)),
        };
        let laid = lay_out(&self.question, room);
        self.panel = laid.panel.at(page.origin);
        let line = |line: Line| in_window(line, page.origin);
        self.lines = std::iter::once(laid.title)
            .chain(laid.message)
            .map(line)
            .collect();
        let put = |button: &Entity<Button>, at: PlacedButton, cx: &mut Context<Self>| {
            button.update(cx, |button, cx| {
                button.words = Words::Placed(in_window(at.words, page.origin));
                button.place(at.frame.at(page.origin), cx);
            });
        };
        put(&self.action, laid.action, cx);
        if let Some(cancel) = laid.cancel {
            put(&self.cancel, cancel, cx);
        }
        if let (Some(field), Some(at)) = (&self.field, laid.field) {
            field.update(cx, |field, cx| {
                field.place(at.frame.at(page.origin), at.control.at(page.origin), cx);
            });
        }
        cx.notify();
    }

    /// Answers with what is typed, or any words for a yes (`takes`); else cancels it.
    fn answer(&mut self, takes: bool, cx: &mut Context<Self>) {
        let typed = |field: &Entity<Field>| field.read(cx).editing.content.clone();
        let said = takes.then(|| self.field.as_ref().map(typed).unwrap_or_default());
        cx.emit(Answered(said));
    }

    /// Return and Escape while no field has them. No other key reaches the page.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.platform || held.control {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.answer(true, cx),
            "escape" => self.answer(false, cx),
            _ if self.field.is_some() => return,
            _ => {}
        }
        cx.stop_propagation();
    }
}

/// `line`, laid out from the page's corner, in the window, where that corner is at `origin`.
fn in_window(line: Line, origin: Point<Pixels>) -> Line {
    let (x, y) = (
        f64::from(f32::from(origin.x)),
        f64::from(f32::from(origin.y)),
    );
    let frame = Rect::new(
        line.frame.x + x,
        line.frame.y + y,
        line.frame.width,
        line.frame.height,
    );
    Line { frame, ..line }
}

impl Render for Asking {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (page, panel, lines) = (self.page, self.panel, self.lines.clone());
        let ground = canvas(
            |_, _, _| (),
            move |_, (), window, cx| {
                kit::draw::fill(window, page, color(Token::Ink).alpha(0.5));
                window.paint_quad(gpui::quad(
                    panel,
                    px(14.0),
                    color(Token::Background),
                    px(1.0),
                    color(Token::Border),
                    gpui::BorderStyle::Solid,
                ));
                for line in &lines {
                    line.draw(window, cx, Point::default(), None);
                }
            },
        );
        let says = self.lines.first().map(|line| line.text.clone());
        let cancels = self.question.wants != Wants::Nothing;
        let over = at_window_frames(page)
            .children(self.field.clone())
            .children(cancels.then(|| self.cancel.clone()))
            .child(self.action.clone());
        placed("web-question", cx.entity_id(), page)
            .role(gpui::Role::AlertDialog)
            .aria_label(says.unwrap_or_default())
            .track_focus(&self.focus)
            .occlude()
            .cursor_default()
            .on_key_down(cx.listener(Self::key))
            .child(ground.size_full())
            .child(over)
    }
}
