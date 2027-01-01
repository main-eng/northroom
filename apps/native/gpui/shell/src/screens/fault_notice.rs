//! The notice at the foot of a live page in which something went wrong (`page::faults`): that it
//! did, a button that puts a widget back as it was, one that has an agent fix it, and a mark that
//! puts the notice away. It is drawn over the page and takes the presses on itself alone. The
//! pointer resting on its words is told what the page said.

use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Bounds, Context, Entity, EventEmitter, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Render, Role, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, canvas, px,
};
use kit::controls::button::{Button, Look, Pressed, Words as Label};
use kit::controls::close::{self, Shown, State};
use kit::controls::{Faced, Frame, at_window_frames, placed};
use kit::theme::{Token, color};
use northroom_core::geometry::Rect;
use northroom_core::page::faults::{self, Fault, Placed, TITLE_FONT, Words};

/// What the person answered, or rests the pointer on.
pub enum Answer {
    GoBack,
    Fix,
    PutAway,
    /// A part of the notice with something to say, and what (`None`: the pointer left it).
    Rests(Option<(Bounds<Pixels>, String)>),
}

/// The parts of the notice that say more to a pointer resting on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Title,
    Back,
    Fix,
    Away,
}

pub struct FaultNotice {
    words: Words,
    /// What the page said.
    says: String,
    /// The page's frame in the window, at whose foot it is.
    page: Bounds<Pixels>,
    laid: Placed,
    back: Option<Entity<Button>>,
    fix: Option<Entity<Button>>,
    away: State,
    /// What the pointer rests on. A part can hear that the pointer left it after the next one
    /// hears that it came.
    over: Option<Part>,
    /// It has been in sight long enough that a press on it is meant for it.
    settled: bool,
    _heard: Vec<Subscription>,
    _settles: Task<()>,
}

impl EventEmitter<Answer> for FaultNotice {}

impl FaultNotice {
    pub fn new(words: Words, fault: &Fault, cx: &mut Context<Self>) -> Self {
        let mut button = |look, title: &str| {
            let title = title.to_owned();
            let label = Label::Title {
                title,
                icon: None,
                inset: 10.0,
            };
            cx.new(|_| Button {
                enabled: false,
                ..Button::new(look, label)
            })
        };
        let back = words.back.map(|(title, _)| button(Look::Outline, title));
        let asks = words.fix_hint.is_some();
        let fix = asks.then(|| button(Look::Primary, words.fix));
        let settles = cx.spawn(async move |notice, cx| {
            cx.background_executor().timer(faults::SETTLES).await;
            let _ = notice.update(cx, Self::settle);
        });
        let mut heard = Vec::new();
        if let Some(back) = &back {
            heard.push(cx.subscribe(back, |_, _, _: &Pressed, cx| cx.emit(Answer::GoBack)));
            heard.push(cx.observe(back, |notice, back, cx| {
                notice.pointed_at(Part::Back, &back, cx);
            }));
        }
        if let Some(fix) = &fix {
            heard.push(cx.subscribe(fix, |_, _, _: &Pressed, cx| cx.emit(Answer::Fix)));
            heard.push(cx.observe(fix, |notice, fix, cx| {
                notice.pointed_at(Part::Fix, &fix, cx);
            }));
        }
        Self {
            words,
            says: fault.says.clone(),
            page: Bounds::default(),
            laid: faults::lay_out(Rect::default(), 0.0, None, None),
            back,
            fix,
            away: State::Resting,
            over: None,
            settled: false,
            _heard: heard,
            _settles: settles,
        }
    }

    /// Its buttons and its mark take presses from now on.
    fn settle(&mut self, cx: &mut Context<Self>) {
        self.settled = true;
        for button in [&self.back, &self.fix].into_iter().flatten() {
            button.update(cx, |button, cx| {
                button.enabled = true;
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Places it at the foot of the page at `page` in the window.
    pub fn place(&mut self, page: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        let of = |length: Pixels| f64::from(f32::from(length));
        let (origin, size) = (page.origin, page.size);
        let room = Rect::new(of(origin.x), of(origin.y), of(size.width), of(size.height));
        let title = kit::text::width(self.words.title, TITLE_FONT.face());
        let wide = |button: &Option<Entity<Button>>| {
            let button = button.as_ref()?;
            Some(f64::from(button.read(cx).size().0))
        };
        let (back, fix) = (wide(&self.back), wide(&self.fix));
        self.laid = faults::lay_out(room, f64::from(title), back, fix);
        for (button, at) in [(&self.back, self.laid.back), (&self.fix, self.laid.fix)] {
            if let (Some(button), Some(at)) = (button, at) {
                button.update(cx, |button, cx| button.place(at.bounds(), cx));
            }
        }
        cx.notify();
    }

    /// The pointer came to the button that is `part` or left it, which the button alone knows.
    fn pointed_at(&mut self, part: Part, button: &Entity<Button>, cx: &mut Context<Self>) {
        let over = button.read_with(cx, |button, _| button.hovered && !button.pressed);
        self.rests(part, over, cx);
    }

    /// The pointer is over `part`, or not.
    fn rests(&mut self, part: Part, over: bool, cx: &mut Context<Self>) {
        if over == (self.over == Some(part)) {
            return;
        }
        self.over = over.then_some(part);
        cx.emit(Answer::Rests(self.over.map(|part| self.hint(part))));
    }

    /// Where `part` is, and what it says to a pointer resting on it.
    fn hint(&self, part: Part) -> (Bounds<Pixels>, String) {
        let (at, says) = match part {
            Part::Title => (
                self.laid.title.unwrap_or(self.laid.panel),
                self.says.clone(),
            ),
            Part::Back => {
                let hint = self.words.back.map_or("", |(_, hint)| hint);
                (self.laid.back.unwrap_or(self.laid.panel), hint.to_owned())
            }
            Part::Fix => {
                let hint = self.words.fix_hint.clone();
                (
                    self.laid.fix.unwrap_or(self.laid.panel),
                    hint.unwrap_or_default(),
                )
            }
            Part::Away => (self.laid.away, self.words.away.to_owned()),
        };
        (at.bounds(), says)
    }

    fn away_is(&mut self, state: State, cx: &mut Context<Self>) {
        self.away = state;
        cx.notify();
    }

    fn paint(&self, window: &mut Window, cx: &mut gpui::App) {
        window.paint_quad(gpui::quad(
            self.laid.panel.bounds(),
            px(faults::RADIUS as f32),
            color(Token::Popover),
            px(1.0),
            color(Token::Border),
            gpui::BorderStyle::Solid,
        ));
        if let Some(title) = self.laid.title {
            let line = 20.0;
            let top = title.y + (title.height - line) / 2.0;
            kit::text::draw_line(
                window,
                cx,
                self.words.title,
                TITLE_FONT.face(),
                color(Token::PopoverForeground),
                title.x as f32,
                top as f32,
                line as f32,
                title.width as f32 + 1.0,
                None,
            );
        }
        close::draw(window, cx, self.laid.away.bounds(), self.away, Shown::REST);
    }

    /// The words, which say more to a pointer resting on them. A notice too small for them says
    /// it from what is left of it around its button and its mark.
    fn title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = self.laid.title.unwrap_or(self.laid.panel).bounds();
        placed("fault-title", cx.entity_id(), at).on_hover(
            cx.listener(|notice, over: &bool, _, cx| notice.rests(Part::Title, *over, cx)),
        )
    }

    fn away(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = self.laid.away.bounds();
        placed("fault-away", cx.entity_id(), at)
            .role(Role::Button)
            .aria_label(self.words.away)
            .on_hover(cx.listener(|notice, over: &bool, _, cx| {
                notice.away_is(State::of(*over), cx);
                notice.rests(Part::Away, *over, cx);
            }))
            .when(self.settled, |away| {
                away.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|notice, _, _, cx| notice.away_is(State::Pressed, cx)),
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Answer::PutAway)))
            })
    }
}

impl Render for FaultNotice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.laid.panel.bounds();
        let notice = cx.entity();
        let drawn = canvas(
            |_, _, _| (),
            move |_, (), window, cx| notice.update(cx, |notice, cx| notice.paint(window, cx)),
        );
        let parts = at_window_frames(panel)
            .child(self.title(cx))
            .children(self.back.clone().filter(|_| self.laid.back.is_some()))
            .children(self.fix.clone())
            .child(self.away(cx));
        placed("page-fault", cx.entity_id(), panel)
            .role(Role::Status)
            .aria_label(format!("{}: {}", self.words.title, self.says))
            .occlude()
            .cursor_default()
            .child(drawn.size_full())
            .child(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};
    use northroom_core::page::faults::{Faults, SETTLES, Shown};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// What was answered, in order, by a word for each.
    type Answers = Rc<RefCell<Vec<String>>>;

    /// The notice of an error over a page of 340 by 300, whose Fix asks `agent`.
    fn shown<'a>(
        cx: &'a mut TestAppContext,
        agent: Option<&str>,
    ) -> (Entity<FaultNotice>, Answers, &'a mut VisualTestContext) {
        kit::nr::nr_app_start();
        cx.update(|cx| kit::text::install(cx.text_system().clone()));
        let words = Words {
            title: "Something went wrong",
            back: Some(("Go Back", "As it was")),
            fix: "Fix",
            fix_hint: agent.map(|agent| format!("Ask {agent} to fix it")),
            away: "Dismiss",
        };
        let mut faults = Faults::default();
        let message = r#"{"type":"error","kind":"script","text":"boom"}"#;
        assert!(faults.hear(message, Shown::Widget));
        let fault = faults.first().expect("it was heard").clone();
        let (notice, cx) = cx.add_window_view(|_, cx| FaultNotice::new(words, &fault, cx));
        let answers = Answers::default();
        let heard = answers.clone();
        cx.update(|window, cx| {
            window.activate_window();
            cx.subscribe(&notice, move |_, answer: &Answer, _| {
                heard.borrow_mut().push(match answer {
                    Answer::GoBack => "back".to_owned(),
                    Answer::Fix => "fix".to_owned(),
                    Answer::PutAway => "away".to_owned(),
                    Answer::Rests(rest) => rest.clone().map_or(String::new(), |(_, says)| says),
                });
            })
            .detach();
            notice.update(cx, |notice, cx| {
                let page = Bounds::new(point(px(0.0), px(0.0)), size(px(340.0), px(300.0)));
                notice.place(page, cx);
            });
            window.draw(cx).clear(cx);
        });
        // A test's window puts its pointer back in the corner as it comes forward.
        cx.run_until_parked();
        (notice, answers, cx)
    }

    #[gpui::test]
    fn each_part_says_what_it_is_and_does_its_own(cx: &mut TestAppContext) {
        let (notice, answers, cx) = shown(cx, Some("Claude"));
        let laid = cx.update(|_, cx| notice.read(cx).laid);
        let (title, fix) = (laid.title.expect("room"), laid.fix.expect("an agent"));
        let back = laid.back.expect("an earlier one");
        // Each hint takes the place of the one before it, and none is left behind: what counts is
        // the last thing said at each move, which is all the window draws.
        for (at, hint) in [
            (title.bounds().center(), "boom"),
            (back.bounds().center(), "As it was"),
            (fix.bounds().center(), "Ask Claude to fix it"),
            (laid.away.bounds().center(), "Dismiss"),
            (title.bounds().center(), "boom"),
            (point(px(5.0), px(5.0)), ""),
        ] {
            cx.simulate_mouse_move(at, None, Modifiers::default());
            assert_eq!(answers.borrow().last().map(String::as_str), Some(hint));
        }

        cx.executor().advance_clock(SETTLES);
        cx.run_until_parked();
        answers.borrow_mut().clear();
        for part in [back, fix, laid.away] {
            cx.simulate_click(part.bounds().center(), Modifiers::default());
        }
        let did = answers
            .borrow()
            .iter()
            .filter(|did| ["back", "fix", "away"].contains(&did.as_str()))
            .count();
        assert_eq!(did, 3, "{:?}", answers.borrow());
    }

    /// A page can throw at the first press of two, or as the pointer comes over a button that lies
    /// where the notice will: the press that follows was not meant for the notice.
    #[gpui::test]
    fn a_press_as_the_notice_comes_starts_nothing(cx: &mut TestAppContext) {
        let (notice, answers, cx) = shown(cx, Some("Claude"));
        let laid = cx.update(|_, cx| notice.read(cx).laid);
        let fix = laid.fix.expect("an agent").bounds().center();
        let away = laid.away.bounds().center();
        let did = |what| answers.borrow().iter().any(|did| did == what);
        cx.simulate_click(away, Modifiers::default());
        cx.simulate_click(fix, Modifiers::default());
        assert!(!did("away") && !did("fix"));
        // Held until the button takes presses, it is still a press that was made before.
        cx.simulate_mouse_down(fix, MouseButton::Left, Modifiers::default());
        cx.executor().advance_clock(SETTLES);
        cx.run_until_parked();
        cx.simulate_mouse_up(fix, MouseButton::Left, Modifiers::default());
        assert!(!did("fix"));
        cx.simulate_click(fix, Modifiers::default());
        cx.simulate_click(away, Modifiers::default());
        assert!(did("fix") && did("away"));
    }

    #[gpui::test]
    fn with_no_agent_to_ask_it_only_says_what_happened(cx: &mut TestAppContext) {
        let (notice, _, cx) = shown(cx, None);
        cx.update(|_, cx| {
            let notice = notice.read(cx);
            assert!(notice.fix.is_none() && notice.laid.fix.is_none());
            assert!(notice.laid.title.is_some());
        });
    }
}
