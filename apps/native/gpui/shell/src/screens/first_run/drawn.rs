//! How a step of the first run is drawn: a calm wash behind the words of a question, the answers
//! as large as titles in the theme's own face, the button, and a round picture for each theme.
//! Each step's words come up one after another.

use gpui::{
    App, Bounds, BoxShadow, Corners, Hsla, PathBuilder, Pixels, Point, Role, Window, black, point,
    px, size, white,
};
use kit::controls::{Drawn, Frame};
use kit::core::{c, contains, inset};
use kit::draw::{covering, oval, rounded, stroke};
use kit::lists::thumbs::skin_scene;
use kit::nr::{nr_hover_level, nr_motion_held};
use kit::text::PlatformFace;
use kit::theme::{Token, color, faded};
use northroom_core::first_run::layout::{Answer, Big, Control, Layout, Over, layout, pictures};
use northroom_core::first_run::{FirstRun as Steps, Part, Step};
use northroom_core::theme::Mode;

/// The wash is whole up to here across the window, and gone from there on.
const WASH: (f32, f32) = (0.44, 0.88);
/// How opaque it is over a light theme and over a dark one.
const WASHED: (f32, f32) = (0.80, 0.45);
/// How far words come up from, how long each takes, when the first starts and how long after it
/// the next.
const RISES: f32 = 34.0;
const LASTS: f64 = 0.8;
const STARTS: f64 = 0.18;
const NEXT: f64 = 0.07;
/// How far an answer with no ring moves in as the pointer or the keys reach it.
const REACHED: f32 = 14.0;
/// A painting in its round picture: this much taller than the circle, and which part of what is
/// cut off is to the left and over it, so what the painting is of is in the circle.
const SEEN: (f32, f32, f32) = (1.28, 0.74, 0.55);
/// The pictures are read this many pixels on their long side.
const READ: u32 = 320;

/// A step laid out in the window.
#[derive(Default)]
pub(super) struct Placed {
    origin: Point<Pixels>,
    step: Option<Step>,
    layout: Layout,
    /// The face the answers are in.
    family: &'static str,
    pictures: Vec<Bounds<Pixels>>,
    /// Where the pictures grow under the pointer.
    pub strip: Bounds<Pixels>,
}

/// One thing a screen reader reads, and what pressing it there presses here.
pub(super) struct Heard {
    pub part: Part,
    pub frame: Bounds<Pixels>,
    pub role: Role,
    pub says: String,
    /// Whether it is picked, where it can be.
    pub picked: Option<bool>,
}

/// Whether everything is at once where it was going: the person wants less motion, or a check
/// holds it.
fn still() -> bool {
    kit::platform::reduce_motion() || nr_motion_held(true)
}

/// How far `key` has gone toward being `on`, 0 to 1. Asks for another frame while it goes.
fn level(window: &Window, key: &str, on: bool) -> f32 {
    let end = if on { 1.0 } else { 0.0 };
    if still() {
        return end;
    }
    let key = c(&format!("first-run/{key}"));
    // SAFETY: a NUL-terminated key.
    let hover = unsafe { nr_hover_level(key.as_ptr(), on, kit::motion::now()) };
    let level = hover.level as f32;
    if hover.began || level != end {
        window.request_animation_frame();
    }
    level
}

impl Placed {
    /// `steps` as it stands, in `frame`, with the pointer `over` the pictures.
    pub(super) fn of(
        steps: &mut Steps,
        frame: Bounds<Pixels>,
        over: Option<f32>,
        window: &Window,
    ) -> Self {
        let (width, height) = (f64::from(frame.size.width), f64::from(frame.size.height));
        let weight = steps.worn().1.weight;
        let family = kit::title::face(window, weight).map_or("Inter", |face| face.family);
        let hundred = PlatformFace {
            family,
            size: 100.0,
        };
        let step = steps.step();
        let mut placed = Self {
            origin: frame.origin,
            step: Some(step),
            layout: layout(
                width,
                height,
                &steps.shown(),
                &mut northroom_core::text::typeset::width,
                &mut |words| f64::from(hundred.width(words)),
            ),
            family,
            ..Self::default()
        };
        if step == Step::Theme {
            let on = steps.theme();
            let chosen: Vec<f64> = (0..steps.themes().len())
                .map(|at| f64::from(level(window, &format!("picture/{at}"), at == on)))
                .collect();
            let over = Over {
                at: f64::from(over.unwrap_or_default()),
                grown: f64::from(level(window, "over", over.is_some())),
            };
            placed.pictures = pictures(width, height, &chosen, over)
                .iter()
                .map(|picture| picture.at(frame.origin))
                .collect();
            placed.strip = strip(&placed.pictures);
        }
        placed
    }

    fn at(&self, frame: &northroom_core::geometry::Rect) -> Bounds<Pixels> {
        frame.at(self.origin)
    }

    /// What is under the pointer at `at`.
    pub(super) fn part_at(&self, at: Point<Pixels>) -> Part {
        let control = self
            .layout
            .controls
            .iter()
            .find(|control| control.pressable && contains(&self.at(&control.frame), at));
        if let Some(control) = control {
            return control.part;
        }
        let mut answers = self.layout.answers.iter();
        if let Some(row) = answers.position(|answer| contains(&self.at(&answer.frame), at)) {
            return Part::Row(row);
        }
        if contains(&self.strip, at) {
            let near = self.pictures.iter().position(|picture| {
                (picture.left() - px(4.0)..picture.right() + px(4.0)).contains(&at.x)
            });
            return near.map_or(Part::World, Part::Theme);
        }
        Part::World
    }

    /// Where the pointing hand shows.
    pub(super) fn pressable(&self) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
        let controls = self.layout.controls.iter().filter(|one| one.pressable);
        let answers = self.layout.answers.iter().filter(|one| one.pressable);
        controls
            .map(|control| &control.frame)
            .chain(answers.map(|answer| &answer.frame))
            .map(|frame| self.at(frame))
            .chain(self.pictures.iter().copied())
    }

    /// What a screen reader is told of the step, in the order it is read: the question, the
    /// answers, what can be pressed under them, and the themes by name.
    pub(super) fn heard(&self, steps: &Steps) -> Vec<Heard> {
        let lines = self.layout.lines.iter().map(|line| Heard {
            part: Part::World,
            frame: self.at(&line.frame),
            role: Role::Label,
            says: line.text.clone(),
            picked: None,
        });
        let answers = self.layout.answers.iter().enumerate().map(|(at, answer)| {
            let small = [&answer.note, &answer.also].into_iter().flatten();
            let small = small.map(|line| line.text.as_str());
            let words = std::iter::once(answer.words.text.as_str()).chain(small);
            Heard {
                part: Part::Row(at),
                frame: self.at(&answer.frame),
                role: answer.ring.map_or(Role::Button, |_| Role::CheckBox),
                says: words.collect::<Vec<_>>().join(", "),
                picked: answer.ring.map(|(_, on)| on),
            }
        });
        let controls = self
            .layout
            .controls
            .iter()
            .filter(|control| control.pressable);
        let controls = controls.map(|control| Heard {
            part: control.part,
            frame: self.at(&control.frame),
            role: Role::Button,
            says: control.words.text.clone(),
            picked: None,
        });
        let themes = steps.themes().iter().zip(&self.pictures);
        let themes = themes.enumerate().map(|(at, (theme, picture))| Heard {
            part: Part::Theme(at),
            frame: *picture,
            role: Role::RadioButton,
            says: theme.name.clone(),
            picked: Some(at == steps.theme()),
        });
        lines.chain(answers).chain(controls).chain(themes).collect()
    }

    /// Everything it says, for a check.
    pub(super) fn words(&self) -> Vec<String> {
        let lines = self.layout.lines.iter().map(|line| line.text.clone());
        let answers = self.layout.answers.iter().map(|answer| {
            let small = [&answer.note, &answer.also];
            let small = small.into_iter().flatten().map(|line| line.text.as_str());
            let ring = answer.ring.map(|(_, on)| if on { "●" } else { "○" });
            let words = std::iter::once(answer.words.text.as_str()).chain(small);
            ring.into_iter().chain(words).collect::<Vec<_>>().join(" ")
        });
        let controls = self.layout.controls.iter().map(|control| {
            let on = if control.pressable { "" } else { " (off)" };
            format!("[{}{on}]", control.words.text)
        });
        lines.chain(answers).chain(controls).collect()
    }

    /// The middle of what is called `title`, or of the round picture numbered `theme/…`.
    pub(super) fn point_of(&self, title: &str) -> Option<Point<Pixels>> {
        if let Some(at) = title.strip_prefix("theme/") {
            return Some(self.pictures.get(at.parse::<usize>().ok()?)?.center());
        }
        let answers = self.layout.answers.iter();
        let mut named = answers
            .map(|answer| (&answer.words.text, &answer.frame))
            .chain(
                (self.layout.controls.iter()).map(|control| (&control.words.text, &control.frame)),
            );
        let (_, frame) = named.find(|(words, _)| *words == title)?;
        Some(self.at(frame).center())
    }
}

/// The strip the `pictures` stand in, as tall as the largest of them may be.
fn strip(pictures: &[Bounds<Pixels>]) -> Bounds<Pixels> {
    let (Some(first), Some(last)) = (pictures.first(), pictures.last()) else {
        return Bounds::default();
    };
    let half = px(34.0);
    let middle = first.center().y;
    Bounds::from_corners(
        point(first.left() - px(4.0), middle - half),
        point(last.right() + px(4.0), middle + half),
    )
}

/// What draws it this frame.
pub(super) struct Paint<'a> {
    pub placed: &'a Placed,
    pub pointed: Part,
    /// When the step came.
    pub came: f64,
    pub window: &'a mut Window,
    pub cx: &'a mut App,
}

/// Words on their way up: how much of them shows, and how far they still have to go.
#[derive(Clone, Copy)]
struct Coming {
    shows: f32,
    down: Pixels,
}

impl Coming {
    fn ink(self, colour: Hsla) -> Hsla {
        colour.alpha(colour.a * self.shows)
    }
}

impl Paint<'_> {
    pub(super) fn all(&mut self, steps: &Steps, frame: Bounds<Pixels>, asks: bool) {
        let washed = level(self.window, "wash", asks);
        self.wash(frame, washed);
        if self.placed.step == Some(Step::Open) {
            return self.dark_until_the_painting(frame);
        }
        if self.placed.step == Some(Step::Theme) && !kit::scene::live() {
            self.plain_name(steps, frame);
        }
        let placed = self.placed;
        let coming = self.coming(0);
        for line in &placed.layout.lines {
            let origin = placed.origin + point(px(0.0), coming.down);
            line.draw(self.window, self.cx, origin, Some(coming.ink(line.ink())));
        }
        for (at, answer) in placed.layout.answers.iter().enumerate() {
            self.answer(at, answer);
        }
        let last = placed.layout.answers.len() + 1;
        for control in &placed.layout.controls {
            self.control(control, last);
        }
        for at in 0..placed.pictures.len() {
            self.picture(steps, at);
        }
    }

    /// The `nth` thing of the step.
    fn coming(&self, nth: usize) -> Coming {
        let since = kit::motion::now() - self.came - STARTS - NEXT * nth as f64;
        let part = (since / LASTS).clamp(0.0, 1.0) as f32;
        if still() || part >= 1.0 {
            return Coming {
                shows: 1.0,
                down: px(0.0),
            };
        }
        self.window.request_animation_frame();
        // Quick at first, then a long way slowing down.
        let left = (1.0 - part).powi(4);
        Coming {
            shows: 1.0 - left,
            down: px(RISES * left),
        }
    }

    /// The theme's ground over the picture where the words are, thinning to the right.
    fn wash(&mut self, frame: Bounds<Pixels>, washed: f32) {
        if washed <= 0.0 {
            return;
        }
        let (light, dark) = WASHED;
        let most = if kit::title::is_dark() { dark } else { light };
        let ground = color(Token::Background).alpha(most * washed);
        let (whole, gone) = WASH;
        let (width, height) = (frame.size.width, frame.size.height);
        let solid = Bounds::new(frame.origin, size(width * whole, height));
        self.window.paint_quad(gpui::fill(solid, ground));
        let thins = Bounds::new(
            point(solid.right(), frame.top()),
            size(width * (gone - whole), height),
        );
        let gradient = gpui::linear_gradient(
            90.0,
            gpui::linear_color_stop(ground, 0.0),
            gpui::linear_color_stop(ground.alpha(0.0), 1.0),
        );
        self.window.paint_quad(gpui::fill(thins, gradient));
    }

    /// The opening begins in the dark, so the window is until its painting is up.
    fn dark_until_the_painting(&mut self, frame: Bounds<Pixels>) {
        if !kit::scene::live() && kit::title::plays() {
            self.window.paint_quad(gpui::fill(frame, black()));
        }
    }

    /// The theme's name, where no painting can be drawn with it.
    fn plain_name(&mut self, steps: &Steps, frame: Bounds<Pixels>) {
        let (name, title) = steps.worn();
        let lines = title.lines(name);
        let hundred = PlatformFace {
            family: self.placed.family,
            size: 100.0,
        };
        let widest = lines
            .iter()
            .map(|line| hundred.width(line))
            .fold(1.0, f32::max);
        let (width, height) = (f32::from(frame.size.width), f32::from(frame.size.height));
        let size = (width * 0.7 / widest * 100.0).min(height * 0.2);
        let left = northroom_core::first_run::layout::left(f64::from(width)) as f32;
        let coming = self.coming(0);
        for (at, line) in lines.iter().enumerate() {
            let top = height * 0.2 + size * 1.1 * at as f32;
            let words = Big {
                text: (*line).to_owned(),
                frame: northroom_core::geometry::Rect::new(
                    f64::from(left),
                    f64::from(top),
                    0.0,
                    f64::from(size * 1.1),
                ),
                size: f64::from(size),
            };
            self.big(
                &words,
                coming.ink(color(Token::Foreground)),
                (px(0.0), coming.down),
            );
        }
    }

    fn big(&mut self, words: &Big, ink: Hsla, (across, down): (Pixels, Pixels)) {
        let face = PlatformFace {
            family: self.placed.family,
            size: words.size as f32,
        };
        let line = self.placed.at(&words.frame);
        let (ascent, descent) = face.metrics(self.cx);
        let tall = f32::from(line.size.height);
        let baseline = f32::from(line.top() + down) + (tall - ascent - descent) / 2.0 + ascent;
        let x = f32::from(line.left() + across);
        face.paint(self.window, self.cx, &words.text, ink, x, baseline);
    }

    fn answer(&mut self, at: usize, answer: &Answer) {
        let coming = self.coming(at + 1);
        let on = level(self.window, &format!("on/{at}"), answer.on);
        let ringed = answer.ring.is_some();
        let picked = answer.ring.is_some_and(|(_, on)| on);
        let picked = level(self.window, &format!("picked/{at}"), picked);
        let reached = if ringed { 0.68 } else { 1.0 };
        let ink = 0.5 + (reached - 0.5) * on;
        let ink = ink + (1.0 - ink) * picked;
        let across = if ringed { px(0.0) } else { px(REACHED * on) };
        let foreground = color(Token::Foreground);
        if let Some((ring, _)) = &answer.ring {
            let mut ring = self.placed.at(ring);
            ring.origin.y += coming.down;
            self.ring(ring, coming, on, picked);
        }
        let ink = coming.ink(foreground.alpha(foreground.a * ink));
        self.big(&answer.words, ink, (across, coming.down));
        for line in [&answer.note, &answer.also].into_iter().flatten() {
            let origin = self.placed.origin + point(across, coming.down);
            line.draw(self.window, self.cx, origin, Some(coming.ink(line.ink())));
        }
    }

    /// The ring before an answer: open, or filled with a tick, with a halo where the keys are.
    fn ring(&mut self, ring: Bounds<Pixels>, coming: Coming, on: f32, picked: f32) {
        let (ink, fill) = (color(Token::Foreground), color(Token::Cta));
        let radius = f32::from(ring.size.width) / 2.0;
        if on > 0.0 {
            let tone = if picked > 0.5 {
                faded(fill, 0.32)
            } else {
                faded(ink, 0.16)
            };
            let halo = coming.ink(faded(tone, f64::from(on)));
            stroke(
                self.window,
                inset(ring, -2.5, -2.5),
                halo,
                radius + 2.5,
                5.0,
            );
        }
        let line = coming.ink(faded(ink, f64::from((0.45 + 0.55 * on) * (1.0 - picked))));
        stroke(self.window, inset(ring, 1.0, 1.0), line, radius - 1.0, 2.0);
        if picked <= 0.0 {
            return;
        }
        oval(
            self.window,
            ring,
            coming.ink(faded(fill, f64::from(picked))),
        );
        self.tick(
            ring,
            coming.ink(faded(color(Token::CtaForeground), f64::from(picked))),
            picked,
        );
    }

    fn tick(&mut self, ring: Bounds<Pixels>, ink: Hsla, grown: f32) {
        // Twelfths of a square over the middle of the ring.
        let across = ring.size.width * (0.62 * (0.4 + 0.6 * grown));
        let corner = ring.center() - point(across / 2.0, across / 2.0);
        let at = |x: f32, y: f32| corner + point(across * (x / 12.0), across * (y / 12.0));
        let mut path = PathBuilder::stroke(across * (2.0 / 12.0));
        path.move_to(at(2.5, 6.4));
        path.line_to(at(4.9, 8.8));
        path.line_to(at(9.5, 3.4));
        if let Ok(path) = path.build() {
            self.window.paint_path(path, ink);
        }
    }

    fn control(&mut self, control: &Control, nth: usize) {
        let coming = self.coming(nth);
        let over = control.pressable && (control.on || self.pointed == control.part);
        let over = level(self.window, &format!("control/{:?}", control.part), over);
        let mut frame = self.placed.at(&control.frame);
        frame.origin.y += coming.down;
        let origin = self.placed.origin + point(px(0.0), coming.down);
        if !control.filled {
            let ink = faded(control.words.ink(), f64::from(1.0 + 0.35 * over));
            control
                .words
                .draw(self.window, self.cx, origin, Some(coming.ink(ink)));
            return;
        }
        let shows = if control.pressable { 1.0 } else { 0.28 };
        let coming = Coming {
            shows: coming.shows * shows,
            ..coming
        };
        let grown = inset(
            frame,
            f32::from(frame.size.width) * -0.02 * over,
            f32::from(frame.size.height) * -0.02 * over,
        );
        let radius = f32::from(grown.size.height) / 2.0;
        let shadow = BoxShadow {
            color: black().alpha(0.28 * coming.shows),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(34.0),
            spread_radius: px(0.0),
            inset: false,
        };
        let corners = Corners::all(px(radius));
        self.window.paint_drop_shadows(grown, corners, &[shadow]);
        rounded(
            self.window,
            grown,
            coming.ink(color(Token::Foreground)),
            radius,
        );
        let ink = coming.ink(color(Token::Background));
        control.words.draw(self.window, self.cx, origin, Some(ink));
    }

    /// The `at`th theme's round picture.
    fn picture(&mut self, steps: &Steps, at: usize) {
        let coming = self.coming(1);
        let mut frame = self.placed.pictures[at];
        frame.origin.y += coming.down;
        let radius = f32::from(frame.size.width) / 2.0;
        let on = level(self.window, &format!("picture/{at}"), at == steps.theme());
        let shadow = BoxShadow {
            color: black().alpha(0.4 * coming.shows),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(14.0),
            spread_radius: px(0.0),
            inset: false,
        };
        let corners = Corners::all(px(radius));
        self.window.paint_drop_shadows(frame, corners, &[shadow]);
        let (mode, ground) = if kit::title::is_dark() {
            (Mode::Dark, gpui::rgb(0x0011_1111).into())
        } else {
            (Mode::Light, white())
        };
        oval(self.window, frame, coming.ink(ground));
        if let Some(image) = skin_scene(&steps.themes()[at].id, mode, READ) {
            let (tall, left, over) = SEEN;
            let whole = px(f32::from(frame.size.height) * tall);
            // As wide as it comes at that height, cut where the painting's subject is.
            let shape = covering(&image, Bounds::new(frame.origin, size(px(0.01), whole)));
            let wide = shape.map_or(whole, |shape| shape.size.width);
            let across = size(wide, whole);
            let corner = point(
                frame.left() + (frame.size.width - across.width) * left,
                frame.top() + (frame.size.height - across.height) * over,
            );
            let painted = Bounds::new(corner, across);
            let _ = self
                .window
                .paint_image(frame, painted, corners, image, 0, false);
        }
        let line = coming.ink(white().alpha(0.28 * (1.0 - on)));
        stroke(self.window, frame, line, radius, 1.0);
        if on > 0.0 {
            let ink = coming.ink(faded(color(Token::Foreground), f64::from(on)));
            stroke(
                self.window,
                inset(frame, -1.25, -1.25),
                ink,
                radius + 1.25,
                2.5,
            );
        }
    }
}
