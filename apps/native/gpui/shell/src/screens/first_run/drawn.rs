//! How a step of the first run is drawn: a calm wash behind the words of a question, the answers
//! as large as titles in the theme's own face, the button, and the moods with their pictures.
//! Each step's words come up one after another.

use gpui::{
    App, Background, Bounds, BoxShadow, Corners, Hsla, PathBuilder, Pixels, Point, Role, Window,
    black, point, px, size, white,
};
use kit::controls::{Drawn, Frame};
use kit::core::{c, contains, inset};
use kit::draw::{cover, oval, rounded, stroke};
use kit::lists::thumbs::skin_scene;
use kit::nr::{nr_hover_level, nr_motion_held};
use kit::text::PlatformFace;
use kit::theme::{Token, color, faded};
use northroom_core::first_run::layout::{Answer, Big, Control, Layout, foot, layout};
use northroom_core::first_run::{FirstRun as Steps, Part, Step};
use northroom_core::geometry::Rect;
use northroom_core::theme::Mode;

/// The wash is whole up to here across the window, and gone from there on.
const WASH: (f32, f32) = (0.44, 0.88);
/// How opaque it is over a light theme and over a dark one.
const WASHED: (f32, f32) = (0.80, 0.45);
/// How opaque the ground behind the moods and the pictures is part of the way down, and at the
/// window's foot, and how far down the first of them is.
const FOOT: (f32, f32, f32) = (0.78, 0.88, 0.34);
/// How far words come up from, how long each takes, when the first starts and how long after it
/// the next.
const RISES: f32 = 34.0;
const LASTS: f64 = 0.8;
const STARTS: f64 = 0.18;
const NEXT: f64 = 0.07;
/// How far an answer with no ring moves in as the pointer or the keys reach it.
const REACHED: f32 = 14.0;
/// How round a picture's corners are, and how far it rises under the pointer.
const PICTURE: (f32, f32) = (10.0, 4.0);
/// How far the pictures of a mood come up from, how long each takes, and how long after it the
/// next.
const DEALT: (f32, f64, f64) = (12.0, 0.42, 0.022);

/// A step laid out in the window.
#[derive(Default)]
pub(super) struct Placed {
    origin: Point<Pixels>,
    step: Option<Step>,
    layout: Layout,
    /// The face the answers are in.
    family: &'static str,
    /// The place of the first picture in sight among all the themes.
    first: usize,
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
    /// `steps` as it stands, in `frame`.
    pub(super) fn of(steps: &mut Steps, frame: Bounds<Pixels>, window: &Window) -> Self {
        let (width, height) = (f64::from(frame.size.width), f64::from(frame.size.height));
        let weight = steps.worn().1.weight;
        let family = kit::title::face(window, weight).map_or("Inter", |face| face.family);
        let hundred = PlatformFace {
            family,
            size: 100.0,
        };
        Self {
            origin: frame.origin,
            step: Some(steps.step()),
            first: steps.themes().in_sight().start,
            layout: layout(
                width,
                height,
                &steps.shown(),
                &mut northroom_core::text::typeset::width,
                &mut |words| f64::from(hundred.width(words)),
            ),
            family,
        }
    }

    fn at(&self, frame: &Rect) -> Bounds<Pixels> {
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
        // The room between two pictures is theirs, half each.
        let near = |picture: &Rect| contains(&inset(self.at(picture), -5.0, -5.0), at);
        let picture = self.layout.pictures.iter().position(near);
        picture.map_or(Part::World, |at| Part::Theme(self.first + at))
    }

    /// Where the pointing hand shows.
    pub(super) fn pressable(&self) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
        let controls = self.layout.controls.iter().filter(|one| one.pressable);
        let answers = self.layout.answers.iter().filter(|one| one.pressable);
        controls
            .map(|control| &control.frame)
            .chain(answers.map(|answer| &answer.frame))
            .chain(&self.layout.pictures)
            .map(|frame| self.at(frame))
    }

    /// What a screen reader is told of the step, in the order it is read: the question, the
    /// answers, what can be pressed under them, the moods first, and the themes in sight by name.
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
            role: match control.part {
                Part::Mood(_) => Role::Tab,
                _ => Role::Button,
            },
            says: control.words.text.clone(),
            picked: matches!(control.part, Part::Mood(_)).then_some(control.on),
        });
        let themes = steps.themes();
        let pictures = themes.in_sight().zip(&self.layout.pictures);
        let themes = pictures.map(|(at, picture)| Heard {
            part: Part::Theme(at),
            frame: self.at(picture),
            role: Role::RadioButton,
            says: themes.all()[at].name.clone(),
            picked: Some(at == themes.on()),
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
            let on = match control.part {
                Part::Mood(_) if control.on => " (on)",
                _ if control.pressable => "",
                _ => " (off)",
            };
            format!("[{}{on}]", control.words.text)
        });
        lines.chain(answers).chain(controls).collect()
    }

    /// The middle of what is called `title`, or of the picture in sight numbered `theme/…`.
    pub(super) fn point_of(&self, title: &str) -> Option<Point<Pixels>> {
        if let Some(at) = title.strip_prefix("theme/") {
            let picture = self.layout.pictures.get(at.parse::<usize>().ok()?)?;
            return Some(self.at(picture).center());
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

/// What draws it this frame.
pub(super) struct Paint<'a> {
    pub placed: &'a Placed,
    pub pointed: Part,
    /// When the step came, and when the pictures in sight did.
    pub came: f64,
    pub dealt: f64,
    pub window: &'a mut Window,
    pub cx: &'a mut App,
}

/// From one colour to the other, at `degrees` as a page's gradient has them.
fn thinning(degrees: f32, from: Hsla, to: Hsla) -> Background {
    gpui::linear_gradient(
        degrees,
        gpui::linear_color_stop(from, 0.0),
        gpui::linear_color_stop(to, 1.0),
    )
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
        let picks = self.placed.step == Some(Step::Theme);
        let washed = level(self.window, "foot", picks);
        self.foot(frame, washed);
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
        for (at, picture) in placed.layout.pictures.iter().enumerate() {
            self.picture(steps, at, placed.at(picture));
        }
    }

    /// The `nth` thing of the step.
    fn coming(&self, nth: usize) -> Coming {
        self.rising(self.came + STARTS + NEXT * nth as f64, LASTS, RISES)
    }

    /// What began to come up `from` below at `began`, and takes this long.
    fn rising(&self, began: f64, lasts: f64, from: f32) -> Coming {
        let part = ((kit::motion::now() - began) / lasts).clamp(0.0, 1.0) as f32;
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
            down: px(from * left),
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
        let gradient = thinning(90.0, ground, ground.alpha(0.0));
        self.window.paint_quad(gpui::fill(thins, gradient));
    }

    /// The theme's ground coming up behind the moods and the pictures, so they read on any painting.
    fn foot(&mut self, frame: Bounds<Pixels>, washed: f32) {
        if washed <= 0.0 {
            return;
        }
        let (width, height) = (f64::from(frame.size.width), f64::from(frame.size.height));
        let whole = foot(width, height).at(frame.origin);
        let (part, most, down) = FOOT;
        let ground = |shows: f32| color(Token::Background).alpha(shows * washed);
        let middle = whole.top() + whole.size.height * down;
        let upper = Bounds::from_corners(whole.origin, point(whole.right(), middle));
        let lower = Bounds::from_corners(point(whole.left(), middle), whole.bottom_right());
        for (bounds, from, to) in [(upper, 0.0, part), (lower, part, most)] {
            let gradient = thinning(180.0, ground(from), ground(to));
            self.window.paint_quad(gpui::fill(bounds, gradient));
        }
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
                frame: Rect::new(f64::from(left), f64::from(top), 0.0, f64::from(size * 1.1)),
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

    /// The `at`th of the pictures in sight, in `frame`.
    fn picture(&mut self, steps: &Steps, at: usize, mut frame: Bounds<Pixels>) {
        let (from, lasts, next) = DEALT;
        let coming = self.coming(1);
        let dealt = self.rising(self.dealt + next * at as f64, lasts, from);
        let theme = self.placed.first + at;
        let over = self.pointed == Part::Theme(theme);
        let over = level(self.window, &format!("over/{theme}"), over);
        let on = theme == steps.themes().on();
        let on = level(self.window, &format!("picture/{theme}"), on);
        let (radius, rises) = PICTURE;
        frame.origin.y += coming.down + dealt.down - px(rises * over);
        let shows = coming.shows * dealt.shows;
        let shadow = BoxShadow {
            color: black().alpha(0.34 * shows),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(14.0),
            spread_radius: px(0.0),
            inset: false,
        };
        let corners = Corners::all(px(radius));
        self.window.paint_drop_shadows(frame, corners, &[shadow]);
        if on > 0.0 {
            // A ring round it, and the theme's ground between them.
            let ink = |token| color(token).alpha(on * shows);
            let ring = inset(frame, -4.25, -4.25);
            rounded(self.window, ring, ink(Token::Background), radius + 4.25);
            stroke(
                self.window,
                ring,
                ink(Token::Foreground),
                radius + 4.25,
                2.5,
            );
        }
        let (mode, ground) = if kit::title::is_dark() {
            (Mode::Dark, gpui::rgb(0x0011_1111).into())
        } else {
            (Mode::Light, white())
        };
        rounded(self.window, frame, ground.alpha(shows), radius);
        // About twice as many pixels as points, in one of two sizes: read at just the tile's,
        // every picture went blank at each step of a window being resized.
        let pixels = if frame.size.width > px(160.0) {
            640
        } else {
            320
        };
        if let Some(image) = skin_scene(&steps.themes().all()[theme].id, mode, pixels) {
            cover(self.window, &image, frame, corners);
        }
        let line = white().alpha(0.22 * shows * (1.0 - on));
        stroke(self.window, frame, line, radius, 1.0);
    }
}
