//! What a web page asks the person (`web::question`), drawn over the page as a warning dialog is
//! over the window: who asks, what it says, a field when it wants words, and its buttons. It
//! takes the presses and the keys of the page alone: the address row, the other tabs and the
//! rest of the app go on. Return presses OK and Escape cancels, as in Safari. A page can ask
//! again at once, so what is left of a press or a key that answered the question before, the
//! second press of a double click or a key still held down, answers nothing.

use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseDownEvent, ParentElement, Pixels, Point,
    Render, StatefulInteractiveElement, Styled, Subscription, Window, canvas, px,
};
use kit::controls::button::{Button, Look, Pressed, Words};
use kit::controls::input::{Changed, Command, Field, Ground, Keys};
use kit::controls::{Drawn, Frame as _, Line, PlacedButton, at_window_frames, placed};
use kit::nr::nr_script_run;
use kit::theme::{Face, Token, color};
use northroom_core::board::Frame;
use northroom_core::geometry::Rect;
use northroom_core::web::question::{Question, Wants, lay_out};

/// The person answered: the words typed, or any for a yes; `None` for a no, or for closing it.
pub struct Answered(pub Option<String>);

/// The person changed the words in its field to these.
pub struct Typed(pub String);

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
    /// A press began on it: a double click's second press is its own only then.
    pressed: bool,
    _heard: Vec<Subscription>,
}

impl EventEmitter<Answered> for Asking {}
impl EventEmitter<Typed> for Asking {}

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
                // What the page gave is typed over; what the person typed goes on.
                if !question.typed {
                    field.editing.select_all();
                }
                field
            });
            heard.push(cx.subscribe(&field, |_, _, typed: &Changed, cx| {
                cx.emit(Typed(typed.0.clone()));
            }));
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
            pressed: false,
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

    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.keys(cx).is_focused(window)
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
        if kit::hosted_input::key_repeats() {
            return;
        }
        let typed = |field: &Entity<Field>| field.read(cx).editing.content.clone();
        let said = takes.then(|| self.field.as_ref().map(typed).unwrap_or_default());
        cx.emit(Answered(said));
    }

    /// A press anywhere on it. One on its buttons takes the keys from nobody.
    fn press(&mut self, press: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.pressed |= press.click_count <= 1;
        if !self.pressed {
            cx.stop_propagation();
            return;
        }
        let buttons = [&self.cancel, &self.action];
        let on =
            |button: &Entity<Button>| kit::core::contains(&button.read(cx).frame, press.position);
        if !buttons.into_iter().any(on) {
            window.focus(&self.keys(cx), cx);
        }
        window.prevent_default();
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
            .capture_any_mouse_down(cx.listener(Self::press))
            .on_key_down(cx.listener(Self::key))
            .child(ground.size_full())
            .child(over)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
        point, size,
    };
    use std::cell::RefCell;
    use std::rc::Rc;

    /// The answers given, in order.
    type Answers = Rc<RefCell<Vec<Option<String>>>>;

    fn question(wants: Wants, words: &str, given: &str) -> Question {
        Question {
            number: 1,
            wants,
            site: "example.com".to_owned(),
            words: words.to_owned(),
            given: given.to_owned(),
            typed: false,
        }
    }

    /// `question` over a page of 1040 by 700, with the keys.
    fn shown(
        cx: &mut TestAppContext,
        question: Question,
    ) -> (Entity<Asking>, Answers, &mut VisualTestContext) {
        kit::nr::nr_app_start();
        cx.update(|cx| kit::text::install(cx.text_system().clone()));
        let (asking, cx) = cx.add_window_view(|window, cx| Asking::new(question, window, cx));
        let answers = Answers::default();
        let heard = answers.clone();
        cx.update(|window, cx| {
            cx.bind_keys(kit::controls::input::bindings());
            window.activate_window();
            cx.subscribe(&asking, move |_, answered: &Answered, _| {
                heard.borrow_mut().push(answered.0.clone());
            })
            .detach();
            asking.update(cx, |asking, cx| {
                let page = Bounds::new(point(px(0.0), px(0.0)), size(px(1040.0), px(700.0)));
                asking.place(page, cx);
            });
            let keys = asking.read(cx).keys(cx);
            window.focus(&keys, cx);
            window.draw(cx).clear(cx);
        });
        (asking, answers, cx)
    }

    /// The press on OK that is number `click_count` of those that follow each other at once.
    fn press_ok(asking: &Entity<Asking>, click_count: usize, cx: &mut VisualTestContext) {
        let ok = |asking: &Asking, cx: &App| asking.action.read(cx).frame.center();
        let position = cx.update(|_, cx| ok(asking.read(cx), cx));
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        cx.simulate_event(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        });
    }

    #[gpui::test]
    fn a_double_click_on_the_question_before_does_not_answer_this_one(cx: &mut TestAppContext) {
        let (asking, answers, cx) = shown(cx, question(Wants::YesOrNo, "Delete it?", ""));
        press_ok(&asking, 2, cx);
        assert_eq!(*answers.borrow(), [], "its first press was elsewhere");
        press_ok(&asking, 1, cx);
        assert_eq!(*answers.borrow(), [Some(String::new())]);
    }

    /// A question that comes while the person types elsewhere is answered by its button with
    /// their keys left where they are, and takes them at a press anywhere else on it.
    #[gpui::test]
    fn a_press_on_a_button_takes_the_keys_from_nobody(cx: &mut TestAppContext) {
        let (asking, answers, cx) = shown(cx, question(Wants::Words, "Who?", "Me"));
        let elsewhere = cx.update(|window, cx| {
            let elsewhere = cx.focus_handle();
            window.focus(&elsewhere, cx);
            window.draw(cx).clear(cx);
            elsewhere
        });
        press_ok(&asking, 1, cx);
        assert_eq!(*answers.borrow(), [Some("Me".to_owned())]);
        assert!(cx.update(|window, _| elsewhere.is_focused(window)));
        cx.simulate_click(point(px(20.0), px(20.0)), Modifiers::default());
        assert!(cx.update(|window, cx| asking.read(cx).has_keys(window, cx)));
    }

    /// What the page gave is typed over; what the person typed is gone on with, and told as it
    /// changes, so that it is there when the tab shows again.
    #[gpui::test]
    fn words_typed_before_another_tab_showed_are_gone_on_with(cx: &mut TestAppContext) {
        for (typed, then) in [(false, "x"), (true, "Mex")] {
            let question = Question {
                typed,
                ..question(Wants::Words, "Who?", "Me")
            };
            let (asking, answers, cx) = shown(cx, question);
            let told = Rc::new(RefCell::new(Vec::new()));
            let heard = told.clone();
            cx.update(|_, cx| {
                cx.subscribe(&asking, move |_, typed: &Typed, _| {
                    heard.borrow_mut().push(typed.0.clone());
                })
                .detach();
            });
            cx.simulate_input("x");
            cx.simulate_keystrokes("enter");
            assert_eq!(*told.borrow(), [then]);
            assert_eq!(*answers.borrow(), [Some(then.to_owned())]);
        }
    }
}
