//! The first run (ADR-0034), over everything while no folder is chosen: the app's name in a
//! painting, then the theme, the AIs, the folder and the signing in. The core has the steps
//! (`northroom_core::first_run`) and where their words stand (`first_run::layout`); the scene
//! under the window draws the painting and the name in it (`kit::title`). This draws the words,
//! hears the pointer and the keys, and does what the core says back.
//! It fills the window, title bar included, and its top strip moves the window as the bar does.

mod drawn;

use super::{Ask, Screen};
use crate::script::probe::Probe;
use drawn::Placed;
use gpui::{
    AccessibleAction, App, Bounds, Context, CursorStyle, DispatchPhase, EventEmitter, FocusHandle,
    Hitbox, HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, PathPromptOptions, Pixels, Point, Render, Role,
    ScrollEvent, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder,
    px,
};
use kit::core::{c, text};
use kit::nr::*;
use kit::title::{Act, Showing};
use northroom_core::first_run::{Does, FirstRun as Steps, Key, Part, Step, reads};
use northroom_core::scene::title::OPENING;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// How long everything stands signed in before the window opens, for the person to see it.
const SETTLES: Duration = Duration::from_millis(900);
/// How far two fingers go sideways for the next theme, and how long until they turn another.
const SWIPE: f32 = 70.0;
const SWIPE_RESTS: f64 = 0.7;

pub struct FirstRun {
    /// None once it is over.
    steps: Option<Steps>,
    /// What the start box is to hold once it is over (`Steps::first_message`).
    first_message: Option<&'static str>,
    keys: FocusHandle,
    frame: Bounds<Pixels>,
    /// How tall the strip at the top that moves the window is: the title bar's height.
    strip: Pixels,
    placed: Rc<Placed>,
    /// When the step came, in the kit's clock: its words come up after it.
    came: f64,
    /// When the pictures in sight came: with the step, or with their mood.
    dealt: f64,
    /// What the pointer is on.
    pointed: Part,
    pulled: f32,
    turned: f64,
    /// The opening plays, or everything is signed in, and a timer goes on from it.
    waits: bool,
    /// The platform's folder picker is open.
    picking: bool,
}

impl FirstRun {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keys = cx.focus_handle();
        window.focus(&keys, cx);
        let first = Self {
            steps: Some(Steps::begin()),
            first_message: None,
            keys,
            frame: Bounds::default(),
            strip: Pixels::ZERO,
            placed: Rc::default(),
            came: kit::motion::now(),
            dealt: 0.0,
            pointed: Part::World,
            pulled: 0.0,
            turned: 0.0,
            waits: false,
            picking: false,
        };
        first.set_scene();
        first
    }

    /// Once the person is through it, what the start box is to hold for them, if anything.
    pub fn is_over(&self) -> Option<Option<&'static str>> {
        self.steps.is_none().then_some(self.first_message)
    }

    /// Says what the scene under the window is there for.
    fn set_scene(&self) {
        kit::title::show(self.steps.as_ref().map(|steps| {
            let (name, title) = steps.worn();
            Showing {
                act: match steps.step() {
                    Step::Open => Act::Opening,
                    Step::Theme => Act::Theme,
                    Step::Agents | Step::Folder | Step::SignIn => Act::Question {
                        dark: kit::title::is_dark(),
                    },
                },
                title,
                name: name.to_owned(),
            }
        }));
    }

    /// Presses a part or a key, and does what the core says back.
    fn tell(&mut self, told: impl FnOnce(&mut Steps) -> Does, cx: &mut Context<Self>) {
        let Some(steps) = &mut self.steps else {
            return;
        };
        let mood = steps.themes().mood();
        let does = told(steps);
        if steps.themes().mood() != mood {
            self.dealt = kit::motion::now();
        }
        self.does(does, cx);
    }

    fn does(&mut self, does: Does, cx: &mut Context<Self>) {
        match does {
            Does::Nothing => return,
            Does::Shows => {}
            Does::Steps => {
                self.came = kit::motion::now();
                self.pointed = Part::World;
                self.waits = false;
            }
            Does::Wears => cx.emit(Ask::ThemeChanged),
            Does::PicksFolder => self.pick_folder(cx),
            Does::Opens(folder) => self.open(folder, cx),
            Does::Ends => self.end(cx),
        }
        cx.notify();
    }

    fn press(&mut self, part: Part, cx: &mut Context<Self>) {
        self.tell(|steps| steps.press(part), cx);
    }

    /// Opens the platform's folder picker, one at a time. Cancelled, the question stays.
    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.picking, true) {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(text(&nr_folder_picker_button()).into()),
        });
        cx.spawn(async move |first, cx| {
            let paths = picked.await.ok().and_then(Result::ok).flatten();
            let folder = paths.and_then(|mut paths| paths.pop());
            let _ = first.update(cx, |first, cx| {
                first.picking = false;
                if let Some((steps, folder)) = first.steps.as_mut().zip(folder) {
                    let does = steps.choose(folder);
                    first.does(does, cx);
                }
            });
        })
        .detach();
    }

    /// Makes `folder` the drive, once the person lets the app read it.
    fn open(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let at = folder.clone();
        let read = cx.background_executor().spawn(async move { reads(&at) });
        cx.spawn(async move |first, cx| {
            let read = read.await;
            let _ = first.update(cx, |first, cx| {
                let refusal = read.err().unwrap_or_else(|| {
                    let support = c(&text(&nr_path(NrPath::Support)));
                    let folder = c(&folder.to_string_lossy());
                    // SAFETY: NUL-terminated paths.
                    text(&unsafe { nr_selection_choose(support.as_ptr(), folder.as_ptr()) })
                });
                if let Some(steps) = &mut first.steps {
                    let does = steps.opened(refusal);
                    first.does(does, cx);
                }
            });
        })
        .detach();
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        if let Some(steps) = self.steps.take() {
            self.first_message = steps.first_message();
            steps.end();
        }
        self.set_scene();
        cx.emit(Ask::Changed);
    }

    /// Goes on by itself: from the opening once it has played, or at once where nothing moves,
    /// and from the last step once every AI is signed in.
    fn goes_on(&mut self, cx: &mut Context<Self>) {
        let Some(steps) = self.steps.as_ref().filter(|_| !self.waits) else {
            return;
        };
        let after = match steps.step() {
            Step::Open if !kit::title::plays() => Duration::ZERO,
            Step::Open if kit::scene::live() => OPENING,
            Step::SignIn if steps.is_settled() => SETTLES,
            _ => return,
        };
        self.waits = true;
        let from = steps.step();
        let timer = cx.background_executor().timer(after);
        cx.spawn(async move |first, cx| {
            timer.await;
            let _ = first.update(cx, |first, cx| {
                let steps = first.steps.as_ref();
                if steps.is_some_and(|steps| steps.step() == from) {
                    first.press(Part::On, cx);
                }
            });
        })
        .detach();
    }

    // MARK: The pointer and the keys

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        // The second press of a double click is no other answer: it would take a pick back, or
        // meet what the next step has where the first one's button was.
        let again = event.click_count > 1;
        window.focus(&self.keys, cx);
        let part = self.placed.part_at(event.position);
        if part == Part::World && event.position.y < self.frame.origin.y + self.strip {
            // As on the title bar: a double click does what the system setting says.
            if again {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
            return;
        }
        if !again {
            self.press(part, cx);
        }
    }

    fn mouse_move(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let part = self.placed.part_at(at);
        let mut changed = std::mem::replace(&mut self.pointed, part) != part;
        if let Some(steps) = self.steps.as_mut().filter(|_| changed) {
            changed |= steps.point(part);
        }
        if changed {
            cx.notify();
        }
    }

    /// Two fingers sideways turn to the next theme or the last, one a swipe.
    fn swiped(&mut self, by: Point<Pixels>, cx: &mut Context<Self>) {
        let now = kit::motion::now();
        let themes = self.steps.as_ref().map(Steps::step) == Some(Step::Theme);
        if !themes || now < self.turned + SWIPE_RESTS {
            self.pulled = 0.0;
            return;
        }
        self.pulled += f32::from(by.x);
        if self.pulled.abs() > SWIPE {
            let key = if self.pulled < 0.0 {
                Key::Right
            } else {
                Key::Left
            };
            self.pulled = 0.0;
            self.turned = now;
            self.key(key, cx);
        }
    }

    fn key(&mut self, key: Key, cx: &mut Context<Self>) {
        self.tell(|steps| steps.key(key), cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let pressed = &event.keystroke;
        let held = pressed.modifiers;
        if held.platform || held.control || held.alt {
            return;
        }
        let key = match pressed.key.as_str() {
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "enter" => Key::Return,
            "space" => Key::Space,
            "escape" => Key::Escape,
            // Tab goes through the answers as the arrows do.
            "tab" if held.shift => Key::Up,
            "tab" => Key::Down,
            _ => return,
        };
        cx.stop_propagation();
        // A key held down does not run through the steps.
        let turns = matches!(key, Key::Up | Key::Down | Key::Left | Key::Right);
        if turns || !event.is_held {
            self.key(key, cx);
        }
    }

    // MARK: Drawing

    fn hear(&self, over: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let first = cx.entity();
        let (pressed, moved, turned) = (over.clone(), over.clone(), over.clone());
        let pressing = first.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && pressed.is_hovered(window) {
                pressing.update(cx, |first, cx| first.mouse_down(event, window, cx));
            }
        });
        let moving = first.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && moved.is_hovered(window) {
                moving.update(cx, |first, cx| first.mouse_move(event.position, cx));
            }
        });
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && turned.should_handle_scroll(window) {
                let by = event.delta.pixel_delta(px(20.0));
                first.update(cx, |first, cx| first.swiped(by, cx));
            }
        });
    }

    /// Lays the step out where the screen is, and what a screen reader reads of it.
    fn lay_out(&mut self, window: &Window, cx: &Context<Self>) -> Vec<impl IntoElement + use<>> {
        let Some(steps) = &mut self.steps else {
            return Vec::new();
        };
        steps.look();
        self.placed = Rc::new(Placed::of(steps, self.frame, window));
        let heard = self.placed.heard(steps).into_iter().enumerate();
        heard
            .map(|(at, one)| {
                let first = cx.entity();
                let press = move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                    first.update(cx, |first, cx| first.press(one.part, cx));
                };
                div()
                    .id(("heard", at))
                    .absolute()
                    .left(one.frame.origin.x - self.frame.origin.x)
                    .top(one.frame.origin.y - self.frame.origin.y)
                    .w(one.frame.size.width)
                    .h(one.frame.size.height)
                    .role(one.role)
                    .aria_label(one.says)
                    .when_some(one.picked, |node, picked| match one.role {
                        Role::Tab => node.aria_selected(picked),
                        _ => node.aria_toggled(picked.into()),
                    })
                    .when(one.part != Part::World, |node| {
                        node.on_a11y_action(AccessibleAction::Click, press)
                    })
            })
            .collect()
    }

    fn paint(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(steps) = &self.steps else {
            return;
        };
        let asks = !matches!(steps.step(), Step::Open | Step::Theme);
        drawn::Paint {
            placed: &self.placed,
            pointed: self.pointed,
            came: self.came,
            dealt: self.dealt,
            window,
            cx,
        }
        .all(steps, self.frame, asks);
    }
}

impl EventEmitter<Ask> for FirstRun {}

impl Screen for FirstRun {
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, laid: &NrWindowLayout, cx: &mut Context<Self>) {
        let strip = px(laid.title_bar.height as f32);
        if self.frame != frame || self.strip != strip {
            self.frame = frame;
            self.strip = strip;
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.keys.clone())
    }

    fn probe(&self, probe: &mut Probe, _: &Window, _: &App) {
        let Some(steps) = &self.steps else {
            return;
        };
        probe.first_run = vec![format!("{:?}", steps.step()), steps.worn().0.to_owned()];
        probe.first_run.extend(self.placed.words());
    }

    fn point_of(&self, title: &str, _: &App) -> Option<Point<Pixels>> {
        self.placed.point_of(title)
    }
}

impl Render for FirstRun {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let heard = self.lay_out(window, cx);
        self.set_scene();
        self.goes_on(cx);
        let (placed, painting) = (self.placed.clone(), cx.entity());
        kit::controls::placed("first-run", cx.entity_id(), self.frame)
            .track_focus(&self.keys)
            .on_key_down(cx.listener(|first, event, _, cx| first.key_down(event, cx)))
            .child(
                canvas(
                    move |bounds, window, _| {
                        let mut over = |part| window.insert_hitbox(part, HitboxBehavior::Normal);
                        let whole = over(bounds);
                        (whole, placed.pressable().map(over).collect::<Vec<_>>())
                    },
                    move |_, (over, parts), window, cx| {
                        painting.update(cx, |first, cx| {
                            first.paint(window, cx);
                            first.hear(&over, window, cx);
                        });
                        for part in &parts {
                            window.set_cursor_style(CursorStyle::PointingHand, part);
                        }
                    },
                )
                .size_full(),
            )
            .children(heard)
    }
}
