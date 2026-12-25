//! Places a deck for its view: the slides one under another, each as large as fits the view,
//! and each slide's shapes, pictures and lines of text where the view draws them.
//!
//! Text is set here, in the app's own face: runs are broken into lines at the spaces that fit
//! their frame, lines sit left, centred or right, and the block sits at the top, middle or
//! bottom of its frame. Text is never shrunk or clipped to its frame: a file's faces are
//! narrower or wider than the app's, so a line may end a little short of or past the frame.

use super::text::Begins;
use super::{
    Align, Anchor, Body, Colour, Command, Deck, Fit, Form, Item, Paragraph, Run, Shape, Slide,
    Spacing, Stroke,
};
use crate::board::card::Font;
use crate::dialog::layout::Measure;
use crate::geometry::Rect;

/// The largest a document's page is drawn, as a share of its own size: across a wide view it
/// stops growing, so its text stays at reading size.
const PAGE_ZOOM_MAX: f64 = 1.5;
/// The space around the slides and between two of them.
pub const MARGIN: f64 = 24.0;
pub const GAP: f64 = 16.0;
/// A line's height as a share of its largest text's size, at single spacing.
const LINE_SHARE: f64 = 1.2;
/// An underline's distance below the middle of its line and its thickness, as shares of the
/// text's size.
const UNDERLINE_DROP: f64 = 0.42;
const UNDERLINE_THICKNESS: f64 = 0.06;

/// Where each slide sits in the view's content, and how tall the content is.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub slides: Vec<Rect>,
    pub height: f64,
}

/// The slides of `deck` for a view `width` × `height`: each as large as fits inside the
/// margins, centred, one under another.
pub fn page(deck: &Deck, width: f64, height: f64) -> Page {
    let room = (
        (width - 2.0 * MARGIN).max(1.0),
        (height - 2.0 * MARGIN).max(1.0),
    );
    let zoom = match deck.fit {
        Fit::Whole => (room.0 / deck.width).min(room.1 / deck.height),
        Fit::Width => (room.0 / deck.width).min(PAGE_ZOOM_MAX),
        Fit::Picture => (room.0 / deck.width).min(room.1 / deck.height).min(1.0),
    };
    let (slide_width, slide_height) = (deck.width * zoom, deck.height * zoom);
    let left = ((width - slide_width) / 2.0).max(0.0);
    let slides: Vec<Rect> = (0..deck.slides.len())
        .map(|index| {
            let top = MARGIN + index as f64 * (slide_height + GAP);
            Rect::new(left, top, slide_width, slide_height)
        })
        .collect();
    let height = slides
        .last()
        .map_or(0.0, |last| last.y + last.height + MARGIN);
    Page { slides, height }
}

/// One line of text in one look, set in a line box `height` tall at `top`. `line_font` is the
/// largest font on its line, whose baseline every run on the line shares.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    /// Where the run these words are of stands in the file, when its text can be changed.
    pub origin: Option<super::Origin>,
    /// Where these words start in their run's text, in bytes.
    pub start: usize,
    pub text: String,
    pub x: f64,
    pub top: f64,
    pub height: f64,
    pub font: Font,
    pub line_font: Font,
    pub colour: Colour,
    pub begins: Begins,
}

/// One thing a slide's view draws, in the view's points.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Fill {
        frame: Rect,
        form: Form,
        colour: Colour,
    },
    Outline {
        frame: Rect,
        form: Form,
        stroke: Stroke,
    },
    Picture {
        frame: Rect,
        picture: usize,
        crop: [f64; 4],
    },
    Words(Words),
    /// A figure, its commands in the view's points.
    Figure {
        commands: Vec<Command>,
        colour: Colour,
    },
}

/// Where a slide is drawn: its top-left in the view and how much larger than its own points.
#[derive(Clone, Copy)]
struct Stage {
    x: f64,
    y: f64,
    zoom: f64,
}

impl Stage {
    fn place(self, frame: Rect) -> Rect {
        Rect::new(
            self.x + frame.x * self.zoom,
            self.y + frame.y * self.zoom,
            frame.width * self.zoom,
            frame.height * self.zoom,
        )
    }

    fn point(self, x: f64, y: f64) -> (f64, f64) {
        (self.x + x * self.zoom, self.y + y * self.zoom)
    }

    fn command(self, command: Command) -> Command {
        match command {
            Command::Move(x, y) => {
                let (x, y) = self.point(x, y);
                Command::Move(x, y)
            }
            Command::Line(x, y) => {
                let (x, y) = self.point(x, y);
                Command::Line(x, y)
            }
            Command::Quad(cx, cy, x, y) => {
                let ((cx, cy), (x, y)) = (self.point(cx, cy), self.point(x, y));
                Command::Quad(cx, cy, x, y)
            }
            Command::Cubic(ax, ay, bx, by, x, y) => {
                let (a, b, end) = (self.point(ax, ay), self.point(bx, by), self.point(x, y));
                Command::Cubic(a.0, a.1, b.0, b.1, end.0, end.1)
            }
            Command::Close => Command::Close,
        }
    }

    fn form(self, form: Form) -> Form {
        match form {
            Form::Rounded(radius) => Form::Rounded(radius * self.zoom),
            Form::Box | Form::Oval | Form::Line { .. } => form,
        }
    }

    fn font(self, font: Font) -> Font {
        Font {
            size: font.size * self.zoom,
            ..font
        }
    }
}

fn font_of(run: &Run, scale: f64) -> Font {
    Font {
        slanted: run.italic,
        ..Font::sans(
            run.size * scale,
            if run.bold { Font::BOLD } else { Font::REGULAR },
        )
    }
}

/// A stretch of one run on a line.
struct Segment<'a> {
    run: &'a Run,
    /// Where the stretch starts in the run's text, in bytes.
    start: usize,
    text: String,
    width: f64,
}

/// A line being filled: its segments, their width, and its largest text size.
#[derive(Default)]
struct Line<'a> {
    segments: Vec<Segment<'a>>,
    width: f64,
    size: f64,
    begins: Begins,
}

impl<'a> Line<'a> {
    /// The line after this one, begun because this one has no room left.
    fn wrapped(&self) -> Self {
        let ended = |segment: &Segment| segment.text.ends_with(char::is_whitespace);
        Self {
            begins: match self.segments.last().is_none_or(ended) {
                true => Begins::Word,
                false => Begins::InsideWord,
            },
            ..Self::default()
        }
    }

    /// Adds a word of `run`, joining it to the segment before when that is the same run.
    fn push(&mut self, run: &'a Run, (start, word): (usize, &str), width: f64, size: f64) {
        self.width += width;
        self.size = self.size.max(size);
        match self.segments.last_mut() {
            Some(last) if std::ptr::eq(last.run, run) => {
                last.text.push_str(word);
                last.width += width;
            }
            _ => self.segments.push(Segment {
                run,
                start,
                text: word.to_owned(),
                width,
            }),
        }
    }

    /// Drops the spaces that end the line, so they don't push centred or right-set text off
    /// its place.
    fn trim(&mut self, scale: f64, measure: &mut Measure) {
        let Some(last) = self.segments.last_mut() else {
            return;
        };
        let trimmed = last.text.trim_end_matches(' ').len();
        if trimmed == last.text.len() {
            return;
        }
        last.text.truncate(trimmed);
        let width = measure(&last.text, font_of(last.run, scale));
        self.width += width - last.width;
        last.width = width;
    }
}

/// Breaks a paragraph's runs into lines. A word goes to the next line when the line it would
/// join has no room left for it; `room` gives each line's width by its number, and is
/// unbounded for text that does not wrap. A line-break run always starts a line.
fn break_lines<'a>(
    paragraph: &'a Paragraph,
    scale: f64,
    room: impl Fn(usize) -> f64,
    measure: &mut Measure,
) -> Vec<Line<'a>> {
    let mut lines = vec![Line::default()];
    for run in &paragraph.runs {
        let (font, size) = (font_of(run, scale), run.size * scale);
        if run.text == "\n" {
            lines.push(Line::default());
            continue;
        }
        let mut start = 0;
        for word in run.text.split_inclusive(' ') {
            let placed = (start, word);
            start += word.len();
            let width = measure(word, font);
            let fits = width - measure(" ", font) * f64::from(u8::from(word.ends_with(' ')));
            let line = lines.last().expect("a line");
            if !line.segments.is_empty() && line.width + fits > room(lines.len() - 1) {
                let next = line.wrapped();
                lines.push(next);
            }
            lines
                .last_mut()
                .expect("a line")
                .push(run, placed, width, size);
        }
    }
    for line in &mut lines {
        line.trim(scale, measure);
    }
    lines
}

/// A distance in a paragraph whose text is `size` points.
fn distance(spacing: Spacing, size: f64) -> f64 {
    match spacing {
        Spacing::Share(share) => share * size * LINE_SHARE,
        Spacing::Points(points) => points,
    }
}

/// A paragraph broken into lines, with what its placing needs.
struct Set<'a> {
    paragraph: &'a Paragraph,
    lines: Vec<Line<'a>>,
    /// Where its first line and its other lines start from the text's left edge.
    first: f64,
    rest: f64,
    /// The gaps above and below it.
    before: f64,
    after: f64,
}

impl Set<'_> {
    /// A line's height: its largest text at the paragraph's spacing, the spacing shrunk as the
    /// file's fit says. An empty line is as tall as the paragraph's own text.
    fn line_height(&self, line: &Line, body: &Body) -> f64 {
        let size = if line.segments.is_empty() {
            self.paragraph.size * body.scale
        } else {
            line.size
        };
        match self.paragraph.line {
            Spacing::Share(share) => share * body.spacing_scale * size * LINE_SHARE,
            Spacing::Points(points) => points,
        }
    }

    fn height(&self, body: &Body) -> f64 {
        let lines: f64 = self
            .lines
            .iter()
            .map(|line| self.line_height(line, body))
            .sum();
        self.before + lines + self.after
    }
}

fn set_paragraph<'a>(
    paragraph: &'a Paragraph,
    body: &Body,
    width: f64,
    measure: &mut Measure,
) -> Set<'a> {
    let rest = paragraph.left;
    // A bullet hangs in the indent, so the first line's text starts with the others.
    let hangs = paragraph.bullet.is_some() && paragraph.indent < 0.0;
    let first = if hangs { rest } else { rest + paragraph.indent };
    let room = |line: usize| {
        if !body.wraps {
            return f64::INFINITY;
        }
        width - if line == 0 { first } else { rest }
    };
    let size = paragraph.size * body.scale;
    Set {
        paragraph,
        lines: break_lines(paragraph, body.scale, room, measure),
        first,
        rest,
        before: distance(paragraph.before, size),
        after: distance(paragraph.after, size),
    }
}

/// The share of a line's spare room that goes before it.
fn lead(align: Align) -> f64 {
    match align {
        Align::Start => 0.0,
        Align::Center => 0.5,
        Align::End => 1.0,
    }
}

/// What text is set in: the stage, the text's own frame on the slide, and the marks made.
struct Setting<'a> {
    stage: Stage,
    inner: Rect,
    body: &'a Body,
    marks: &'a mut Vec<Mark>,
}

impl Setting<'_> {
    /// Adds one stretch of text at `x`, `top` on the slide, and its underline. `start` is where
    /// the stretch stands in the run's text; a bullet, which is no part of it, has none.
    fn add_words(
        &mut self,
        run: &Run,
        (start, text): (Option<usize>, &str),
        at: (f64, f64),
        line: (f64, f64),
        width: f64,
    ) {
        let (height, line_size) = line;
        let font = font_of(run, self.body.scale);
        let place = self.stage.place(Rect::new(at.0, at.1, width, height));
        self.marks.push(Mark::Words(Words {
            origin: start.and(run.origin.clone()),
            start: start.unwrap_or(0),
            text: text.to_owned(),
            x: place.x,
            top: place.y,
            height: place.height,
            font: self.stage.font(font),
            line_font: self.stage.font(Font {
                size: line_size,
                ..font
            }),
            colour: run.colour,
            begins: Begins::Apart,
        }));
        if run.underline {
            let under = Rect::new(
                at.0,
                at.1 + height / 2.0 + font.size * UNDERLINE_DROP,
                width,
                font.size * UNDERLINE_THICKNESS,
            );
            self.marks.push(Mark::Fill {
                frame: self.stage.place(under),
                form: Form::Box,
                colour: run.colour,
            });
        }
    }

    /// Adds one line at `top`: its bullet when it is the paragraph's first, then its segments
    /// from where its alignment starts them.
    fn add_line(&mut self, set: &Set, number: usize, top: f64, measure: &mut Measure) {
        let line = &set.lines[number];
        let height = set.line_height(line, self.body);
        let start = if number == 0 { set.first } else { set.rest };
        let spare = self.inner.width - start - line.width;
        let mut x = self.inner.x + start + spare * lead(set.paragraph.align);
        let sizes = (height, line.size);
        let bullet = set.paragraph.bullet.as_ref().filter(|_| number == 0);
        if let (Some(bullet), Some(first)) = (bullet, line.segments.first()) {
            let width = measure(bullet, font_of(first.run, self.body.scale));
            // A hanging bullet sits in the indent; another pushes the text along.
            let hung = x + set.paragraph.indent.min(0.0);
            self.add_words(first.run, (None, bullet), (hung, top), sizes, width);
            if set.paragraph.indent >= 0.0 {
                x += width + measure(" ", font_of(first.run, self.body.scale));
            }
        }
        let first = self.marks.len();
        for segment in &line.segments {
            let stretch = (Some(segment.start), segment.text.as_str());
            self.add_words(segment.run, stretch, (x, top), sizes, segment.width);
            x += segment.width;
        }
        if let Some(Mark::Words(words)) = self.marks.get_mut(first) {
            words.begins = line.begins;
        }
    }

    fn add_paragraphs(&mut self, sets: &[Set], measure: &mut Measure) {
        let height: f64 = sets.iter().map(|set| set.height(self.body)).sum();
        let spare = self.inner.height - height;
        let mut top = self.inner.y
            + match self.body.anchor {
                Anchor::Top => 0.0,
                Anchor::Middle => spare / 2.0,
                Anchor::Bottom => spare,
            };
        for set in sets {
            top += set.before;
            for number in 0..set.lines.len() {
                self.add_line(set, number, top, measure);
                top += set.line_height(&set.lines[number], self.body);
            }
            top += set.after;
        }
    }
}

/// How tall `body`'s text is when set `width` wide, its insets included: what a document is cut
/// into pages by (`flow`).
pub(crate) fn body_height(body: &Body, width: f64, measure: &mut Measure) -> f64 {
    let [left, top, right, bottom] = body.insets;
    let inner = (width - left - right).max(0.0);
    let text: f64 = body
        .paragraphs
        .iter()
        .map(|paragraph| set_paragraph(paragraph, body, inner, measure).height(body))
        .sum();
    top + text + bottom
}

/// Sets a shape's text inside `frame` on the slide.
fn set_body(body: &Body, frame: Rect, stage: Stage, measure: &mut Measure, marks: &mut Vec<Mark>) {
    let [left, top, right, bottom] = body.insets;
    let inner = Rect::new(
        frame.x + left,
        frame.y + top,
        (frame.width - left - right).max(0.0),
        (frame.height - top - bottom).max(0.0),
    );
    let sets: Vec<Set> = body
        .paragraphs
        .iter()
        .map(|paragraph| set_paragraph(paragraph, body, inner.width, measure))
        .collect();
    let mut setting = Setting {
        stage,
        inner,
        body,
        marks,
    };
    setting.add_paragraphs(&sets, measure);
}

fn add_shape(shape: &Shape, stage: Stage, measure: &mut Measure, marks: &mut Vec<Mark>) {
    let (frame, form) = (stage.place(shape.frame), stage.form(shape.form));
    if let Some(colour) = shape.fill {
        marks.push(Mark::Fill {
            frame,
            form,
            colour,
        });
    }
    if let Some(stroke) = shape.stroke {
        let stroke = Stroke {
            width: stroke.width * stage.zoom,
            ..stroke
        };
        marks.push(Mark::Outline {
            frame,
            form,
            stroke,
        });
    }
    if let Some(body) = &shape.text {
        set_body(body, shape.frame, stage, measure, marks);
    }
}

/// What the view draws for slide `slide` of `deck` at `frame` (`page`), back to front: its
/// background, then everything on it. Empty for a slide the deck does not have.
pub fn marks(deck: &Deck, slide: usize, frame: Rect, measure: &mut Measure) -> Vec<Mark> {
    deck.slides.get(slide).map_or_else(Vec::new, |slide| {
        slide_marks(slide, deck.width, frame, measure)
    })
}

/// How many letters of a stretch of words are measured from one place, at most. Each letter's place is
/// the width of the words before it, so a stretch measured whole for each of them would take
/// time by the square of its length, and a file can hold a word of any length.
const MEASURED_TOGETHER: usize = 512;

/// How far from its start each letter of a text ends (`letters`).
pub type Ends<'a> = dyn Fn(&str, Font) -> Vec<Option<f64>> + 'a;

/// The letters slide `slide` of `deck` shows at `frame`, in the order they are drawn, each with
/// the room it takes: what a view selects, copies and finds in. `ends` says how far from its
/// start each letter of a text ends, or `None` for one to be measured (`typeset::ends`).
pub fn letters(
    deck: &Deck,
    slide: usize,
    frame: Rect,
    measure: &mut Measure,
    ends: &Ends,
) -> Vec<super::text::Glyph> {
    marks(deck, slide, frame, measure)
        .iter()
        .filter_map(|mark| match mark {
            Mark::Words(words) => Some(letters_of(words, measure, ends)),
            _ => None,
        })
        .flatten()
        .collect()
}

/// The letters of one stretch of words, each with the room it takes.
fn letters_of(words: &Words, measure: &mut Measure, ends: &Ends) -> Vec<super::text::Glyph> {
    let ends = ends(&words.text, words.font);
    let mut letters: Vec<super::text::Glyph> = Vec::new();
    let (mut left, mut from, mut before) = (0.0, 0, 0.0);
    for ((index, character), known) in words.text.char_indices().zip(ends) {
        if !letters.is_empty() && letters.len().is_multiple_of(MEASURED_TOGETHER) {
            (from, before) = (index, left);
        }
        let end = index + character.len_utf8();
        let right = known.unwrap_or_else(|| before + measure(&words.text[from..end], words.font));
        letters.push(super::text::Glyph {
            text: character.to_string(),
            frame: Rect::new(words.x + left, words.top, right - left, words.height),
            begins: match index {
                0 => words.begins,
                _ => Begins::Apart,
            },
        });
        left = right;
    }
    letters
}

/// A run's text as it is being typed, not yet in the file.
#[derive(Clone, Copy, Debug)]
pub struct Typed<'a> {
    pub origin: &'a super::Origin,
    pub text: &'a str,
}

/// `marks` with the run at `typed.origin` saying `typed.text`, so the page shows text as it
/// is typed, set as the file's own text is.
pub fn marks_typed(
    deck: &Deck,
    slide: usize,
    frame: Rect,
    typed: Typed,
    measure: &mut Measure,
) -> Vec<Mark> {
    let Some(slide) = deck.slides.get(slide) else {
        return Vec::new();
    };
    let mut slide = slide.clone();
    let bodies = slide.items.iter_mut().filter_map(|item| match item {
        Item::Shape(shape) => shape.text.as_mut(),
        Item::Picture(_) | Item::Figure(_) => None,
    });
    for run in bodies
        .flat_map(|body| &mut body.paragraphs)
        .flat_map(|paragraph| &mut paragraph.runs)
    {
        if run.origin.as_ref() == Some(typed.origin) {
            typed.text.clone_into(&mut run.text);
        }
    }
    slide_marks(&slide, deck.width, frame, measure)
}

/// The stretches of the run at `origin` among `marks`, first to last.
fn stretches<'a>(marks: &'a [Mark], origin: &'a super::Origin) -> impl Iterator<Item = &'a Words> {
    marks.iter().filter_map(move |mark| match mark {
        Mark::Words(words) if words.origin.as_ref() == Some(origin) => Some(words),
        _ => None,
    })
}

/// `text[from..to]`, or nothing when either end is not a place between its characters.
fn between(text: &str, from: usize, to: usize) -> &str {
    text.get(from..to).unwrap_or_default()
}

/// Where the caret stands before byte `offset` of `typed`'s text among `marks`: a line one
/// point wide, as tall as the text's own line. `None` when the run shows no words, as an
/// empty one does.
pub fn caret(marks: &[Mark], typed: Typed, offset: usize, measure: &mut Measure) -> Option<Rect> {
    let mut found = None;
    for words in stretches(marks, typed.origin) {
        if found.is_some() && words.start > offset {
            break;
        }
        found = Some(words);
    }
    let words = found?;
    // Spaces that ended a line are not among its words; the caret still moves past them.
    let before = between(typed.text, words.start, offset.max(words.start));
    Some(Rect::new(
        words.x + measure(before, words.font),
        words.top,
        1.0,
        words.height,
    ))
}

/// The byte of `typed`'s text nearest point (`x`, `y`) among `marks`: on the line of the
/// run nearest `y`, the place between two characters nearest `x`.
pub fn offset_at(
    marks: &[Mark],
    typed: Typed,
    (x, y): (f64, f64),
    measure: &mut Measure,
) -> Option<usize> {
    let far = |words: &Words| {
        let down = (y - (words.top + words.height / 2.0)).abs();
        let along = (words.x - x).max(0.0);
        (down, along)
    };
    let words = stretches(marks, typed.origin).min_by(|left, right| {
        far(left)
            .partial_cmp(&far(right))
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let mut nearest = (words.start, (words.x - x).abs());
    for (index, character) in words.text.char_indices() {
        let end = index + character.len_utf8();
        let gap = (words.x + measure(&words.text[..end], words.font) - x).abs();
        if gap < nearest.1 {
            nearest = (words.start + end, gap);
        }
    }
    Some(nearest.0)
}

/// Where bytes `chosen` of `typed`'s text show among `marks`: one frame for each line they
/// are on.
pub fn chosen_frames(
    marks: &[Mark],
    typed: Typed,
    chosen: std::ops::Range<usize>,
    measure: &mut Measure,
) -> Vec<Rect> {
    stretches(marks, typed.origin)
        .filter_map(|words| {
            let end = words.start + words.text.len();
            let (from, to) = (chosen.start.max(words.start), chosen.end.min(end));
            if from >= to {
                return None;
            }
            let left = measure(between(typed.text, words.start, from), words.font);
            let right = measure(between(typed.text, words.start, to), words.font);
            Some(Rect::new(
                words.x + left,
                words.top,
                right - left,
                words.height,
            ))
        })
        .collect()
}

/// What the view draws for `slide`, of a deck `deck_width` points wide, at `frame`.
fn slide_marks(slide: &Slide, deck_width: f64, frame: Rect, measure: &mut Measure) -> Vec<Mark> {
    let stage = Stage {
        x: frame.x,
        y: frame.y,
        zoom: frame.width / deck_width,
    };
    let mut marks = vec![Mark::Fill {
        frame,
        form: Form::Box,
        colour: slide.ground,
    }];
    for item in &slide.items {
        match item {
            Item::Shape(shape) => add_shape(shape, stage, measure, &mut marks),
            Item::Picture(placed) => marks.push(Mark::Picture {
                frame: stage.place(placed.frame),
                picture: placed.picture,
                crop: placed.crop,
            }),
            Item::Figure(figure) => marks.push(Mark::Figure {
                commands: figure
                    .commands
                    .iter()
                    .map(|command| stage.command(*command))
                    .collect(),
                colour: figure.colour,
            }),
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character ten points wide at size 20, and in proportion at other sizes.
    fn measure(text: &str, font: Font) -> f64 {
        text.chars().count() as f64 * font.size / 2.0
    }

    fn run(text: &str) -> Run {
        Run {
            origin: None,
            text: text.to_owned(),
            size: 20.0,
            bold: false,
            italic: false,
            underline: false,
            colour: Colour::BLACK,
        }
    }

    fn paragraph(runs: Vec<Run>) -> Paragraph {
        Paragraph {
            align: Align::Start,
            left: 0.0,
            indent: 0.0,
            line: Spacing::Share(1.0),
            before: Spacing::Points(0.0),
            after: Spacing::Points(0.0),
            bullet: None,
            size: 20.0,
            runs,
        }
    }

    fn deck_of(body: Body, frame: Rect) -> Deck {
        Deck {
            width: 400.0,
            height: 300.0,
            slides: vec![Slide {
                ground: Colour::WHITE,
                items: vec![Item::Shape(Shape {
                    frame,
                    form: Form::Box,
                    fill: None,
                    stroke: None,
                    text: Some(body),
                })],
            }],
            fit: Fit::Whole,
            pictures: Vec::new(),
        }
    }

    fn body(paragraphs: Vec<Paragraph>) -> Body {
        Body {
            insets: [0.0; 4],
            anchor: Anchor::Top,
            wraps: true,
            scale: 1.0,
            spacing_scale: 1.0,
            paragraphs,
        }
    }

    /// The words set for a deck drawn at its own size: text, x, top.
    fn set(deck: &Deck) -> Vec<(String, f64, f64)> {
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        marks(deck, 0, frame, &mut measure)
            .into_iter()
            .filter_map(|mark| match mark {
                Mark::Words(words) => Some((words.text, words.x, words.top)),
                Mark::Fill { .. }
                | Mark::Outline { .. }
                | Mark::Picture { .. }
                | Mark::Figure { .. } => None,
            })
            .collect()
    }

    /// A deck whose one shape, 80 points wide, holds "one two three" in a run that can be
    /// typed over: at ten points a character it sets as "one two" over "three", 24 a line.
    fn typed_deck() -> (Deck, super::super::Origin) {
        let origin = super::super::Origin::unnamed(0..13);
        let words = Run {
            origin: Some(origin.clone()),
            ..run("one two three")
        };
        let deck = deck_of(
            body(vec![paragraph(vec![words])]),
            Rect::new(0.0, 0.0, 80.0, 100.0),
        );
        (deck, origin)
    }

    #[test]
    fn typed_text_is_set_in_the_runs_place_and_the_caret_follows_it() {
        let (deck, origin) = typed_deck();
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        let typed = Typed {
            origin: &origin,
            text: "one two three four",
        };
        let marks = marks_typed(&deck, 0, frame, typed, &mut measure);
        let lines: Vec<(usize, &str, f64)> = stretches(&marks, &origin)
            .map(|words| (words.start, words.text.as_str(), words.top))
            .collect();
        assert_eq!(
            lines,
            [(0, "one two", 0.0), (8, "three", 24.0), (14, "four", 48.0)]
        );
        // Before "two", after the space that ended the first line, and at the end.
        let caret = |offset| caret(&marks, typed, offset, &mut measure).map(|at| (at.x, at.y));
        assert_eq!(caret(4), Some((40.0, 0.0)));
        assert_eq!(caret(8), Some((0.0, 24.0)));
        assert_eq!(caret(18), Some((40.0, 48.0)));
        // A space typed at the end of a line moves the caret, though the line drops it.
        let spaced = Typed {
            origin: &origin,
            text: "one two three four ",
        };
        let marks = marks_typed(&deck, 0, frame, spaced, &mut measure);
        let end = super::caret(&marks, spaced, 19, &mut measure).expect("a caret");
        assert_eq!((end.x, end.y), (50.0, 48.0));
        // An untyped page is as it was.
        assert_eq!(set(&deck).len(), 2);
    }

    /// Each letter's end is to be measured.
    fn asked(text: &str, _: Font) -> Vec<Option<f64>> {
        vec![None; text.chars().count()]
    }

    #[test]
    fn the_letters_of_a_slide_are_placed_without_measuring_each() {
        let said = "Costs fell over the last quarter in every region we measured. ".repeat(8);
        let deck = deck_of(
            body(vec![paragraph(vec![run(&said)])]),
            Rect::new(0.0, 0.0, 400.0, 900.0),
        );
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        let width = &mut crate::text::typeset::width;
        let mut drawing = 0;
        let marks = marks(&deck, 0, frame, &mut |text: &str, font: Font| {
            drawing += 1;
            width(text, font)
        });
        let mut asks = 0;
        let mut counted = |text: &str, font: Font| {
            asks += 1;
            width(text, font)
        };
        let ends = &crate::text::typeset::ends;
        let set = letters(&deck, 0, frame, &mut counted, ends);
        assert!(
            marks.len() > 5 && set.len() > 400,
            "{} {}",
            marks.len(),
            set.len()
        );
        // As many as drawing the slide asks, and the few letters that share a glyph.
        assert!(
            asks < drawing + set.len() / 10,
            "{asks}, {drawing} to draw it"
        );
    }

    #[test]
    fn letters_read_as_the_paragraph_they_are_set_from() {
        // "one two three" sets as two lines and reads as one; a break and a paragraph part.
        let (mut deck, _) = typed_deck();
        let Item::Shape(shape) = &mut deck.slides[0].items[0] else {
            panic!("the deck's one shape");
        };
        let text = shape.text.as_mut().expect("its text");
        let broken = vec![run("a"), run("\n"), run("b")];
        text.paragraphs.push(paragraph(broken));
        let frame = Rect::new(100.0, 0.0, 800.0, 600.0);
        let letters = letters(&deck, 0, frame, &mut measure, &asked);
        let read = super::super::text::text_between(&letters, 0, letters.len() - 1);
        assert_eq!(read, "one two three\na\nb");
        // Each has its own room, at the size the slide is drawn.
        assert_eq!(letters[1].frame, Rect::new(120.0, 0.0, 20.0, 48.0));
        assert_eq!(letters[7].frame, Rect::new(100.0, 48.0, 20.0, 48.0));
    }

    #[test]
    fn a_word_in_two_runs_broken_between_them_reads_as_one() {
        let words = vec![run("aaaa"), run("bbbbbb "), run("cc")];
        let deck = deck_of(
            body(vec![paragraph(words)]),
            Rect::new(0.0, 0.0, 80.0, 100.0),
        );
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        let letters = letters(&deck, 0, frame, &mut measure, &asked);
        assert!(letters[4].frame.y > letters[3].frame.y, "broken there");
        let read = super::super::text::text_between(&letters, 0, letters.len() - 1);
        assert_eq!(read, "aaaabbbbbb cc");
    }

    #[test]
    fn a_long_word_s_letters_stand_where_measuring_it_whole_puts_them() {
        let deck = deck_of(
            body(vec![paragraph(vec![run(&"a".repeat(1000))])]),
            Rect::new(0.0, 0.0, 80.0, 100.0),
        );
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        let set = letters(&deck, 0, frame, &mut measure, &asked);
        assert_eq!(set.len(), 1000);
        let first = set[0].frame.x;
        for (index, letter) in set.iter().enumerate() {
            assert!((letter.frame.x - first - index as f64 * 10.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_long_word_s_letters_are_measured_in_step_with_its_length() {
        let measured = |count: usize| {
            let deck = deck_of(
                body(vec![paragraph(vec![run(&"a".repeat(count))])]),
                Rect::new(0.0, 0.0, 80.0, 100.0),
            );
            let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
            let mut shaped = 0;
            letters(
                &deck,
                0,
                frame,
                &mut |text: &str, font: Font| {
                    shaped += text.len();
                    measure(text, font)
                },
                &asked,
            );
            shaped
        };
        assert!(measured(10_000) <= measured(1_000) * 20);
    }

    #[test]
    fn a_press_finds_the_nearest_place_and_a_selection_has_a_frame_a_line() {
        let (deck, origin) = typed_deck();
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        let typed = Typed {
            origin: &origin,
            text: "one two three",
        };
        let marks = marks(&deck, 0, frame, &mut measure);
        let at = |x, y| offset_at(&marks, typed, (x, y), &mut measure);
        // Nearer the end of "o" than its start; past a line's end; left of the second line.
        assert_eq!(at(8.0, 5.0), Some(1));
        assert_eq!(at(300.0, 5.0), Some(7));
        assert_eq!(at(-5.0, 30.0), Some(8));
        // Below every line is the last line.
        assert_eq!(at(22.0, 90.0), Some(10));
        // "two thr": the end of one line and the start of the next.
        assert_eq!(
            chosen_frames(&marks, typed, 4..11, &mut measure),
            [
                Rect::new(40.0, 0.0, 30.0, 24.0),
                Rect::new(0.0, 24.0, 30.0, 24.0)
            ]
        );
        let other = super::super::Origin::unnamed(40..50);
        let elsewhere = Typed {
            origin: &other,
            text: "",
        };
        assert_eq!(offset_at(&marks, elsewhere, (0.0, 0.0), &mut measure), None);
        assert_eq!(caret(&marks, elsewhere, 0, &mut measure), None);
    }

    #[test]
    fn slides_fit_the_view_and_stack() {
        let mut deck = deck_of(body(vec![]), Rect::new(0.0, 0.0, 1.0, 1.0));
        deck.slides.push(deck.slides[0].clone());
        // Wide view: the height decides. 300 high in 600 of room is twice the size.
        let wide = page(&deck, 2000.0, 648.0);
        assert_eq!(wide.slides[0], Rect::new(600.0, 24.0, 800.0, 600.0));
        assert_eq!(wide.slides[1].y, 24.0 + 600.0 + 16.0);
        assert_eq!(wide.height, 24.0 + 600.0 + 16.0 + 600.0 + 24.0);
        // Narrow view: the width decides.
        let narrow = page(&deck, 248.0, 900.0);
        assert_eq!(narrow.slides[0], Rect::new(24.0, 24.0, 200.0, 150.0));
    }

    #[test]
    fn words_wrap_at_the_frame_and_lines_take_their_alignment() {
        // "one two three" at ten points a character in a frame 80 wide.
        let mut centred = paragraph(vec![run("one two "), run("three")]);
        centred.align = Align::Center;
        let deck = deck_of(body(vec![centred]), Rect::new(100.0, 50.0, 80.0, 200.0));
        assert_eq!(
            set(&deck),
            [
                ("one two".to_owned(), 105.0, 50.0),
                ("three".to_owned(), 115.0, 74.0)
            ]
        );
        // Text that does not wrap stays on one line, each run its own stretch.
        let mut unwrapped = body(vec![paragraph(vec![run("one two "), run("three")])]);
        unwrapped.wraps = false;
        let deck = deck_of(unwrapped, Rect::new(100.0, 50.0, 80.0, 200.0));
        assert_eq!(
            set(&deck),
            [
                ("one two ".to_owned(), 100.0, 50.0),
                ("three".to_owned(), 180.0, 50.0)
            ]
        );
    }

    #[test]
    fn a_block_sits_where_its_anchor_puts_it_inside_its_insets() {
        let mut anchored = body(vec![paragraph(vec![run("a")]), paragraph(vec![run("b")])]);
        anchored.insets = [10.0, 4.0, 10.0, 6.0];
        anchored.anchor = Anchor::Bottom;
        let frame = Rect::new(0.0, 0.0, 100.0, 100.0);
        // Two lines of 24 end at the bottom inset.
        assert_eq!(
            set(&deck_of(anchored.clone(), frame)),
            [("a".to_owned(), 10.0, 46.0), ("b".to_owned(), 10.0, 70.0)]
        );
        anchored.anchor = Anchor::Middle;
        assert_eq!(set(&deck_of(anchored, frame))[0].2, 25.0);
    }

    #[test]
    fn a_bullet_hangs_in_the_indent_and_a_break_starts_a_line() {
        let mut listed = paragraph(vec![run("first"), run("\n"), run("second")]);
        listed.left = 30.0;
        listed.indent = -20.0;
        listed.bullet = Some("•".to_owned());
        listed.before = Spacing::Share(0.5);
        let deck = deck_of(body(vec![listed]), Rect::new(0.0, 0.0, 300.0, 200.0));
        assert_eq!(
            set(&deck),
            [
                ("•".to_owned(), 10.0, 12.0),
                ("first".to_owned(), 30.0, 12.0),
                ("second".to_owned(), 30.0, 36.0)
            ]
        );
    }

    #[test]
    fn everything_scales_with_the_slide() {
        let mut filled = deck_of(
            body(vec![paragraph(vec![run("hi")])]),
            Rect::new(10.0, 10.0, 100.0, 40.0),
        );
        let Item::Shape(shape) = &mut filled.slides[0].items[0] else {
            unreachable!()
        };
        shape.fill = Some(Colour::BLACK);
        shape.form = Form::Rounded(4.0);
        let drawn = marks(
            &filled,
            0,
            Rect::new(50.0, 20.0, 800.0, 600.0),
            &mut measure,
        );
        assert_eq!(
            drawn[1],
            Mark::Fill {
                frame: Rect::new(70.0, 40.0, 200.0, 80.0),
                form: Form::Rounded(8.0),
                colour: Colour::BLACK
            }
        );
        let Mark::Words(words) = &drawn[2] else {
            panic!("the text follows the fill");
        };
        assert_eq!((words.x, words.top, words.height), (70.0, 40.0, 48.0));
        assert_eq!((words.font.size, words.line_font.size), (40.0, 40.0));
        assert!(marks(&filled, 3, Rect::new(0.0, 0.0, 1.0, 1.0), &mut measure).is_empty());
    }

    #[test]
    fn a_long_run_s_letters_stand_where_the_run_is_drawn() {
        let text = format!("{}AVX", "i".repeat(127));
        let mut deck = deck_of(
            body(vec![paragraph(vec![run(&text)])]),
            Rect::new(0.0, 0.0, 4000.0, 100.0),
        );
        deck.width = 4000.0;
        let frame = Rect::new(0.0, 0.0, deck.width, deck.height);
        let width = &mut crate::text::typeset::width;
        let drawn = marks(&deck, 0, frame, width);
        let [Mark::Fill { .. }, Mark::Words(words)] = drawn.as_slice() else {
            panic!("one stretch, drawn together: {drawn:?}");
        };
        let set = letters(&deck, 0, frame, width, &crate::text::typeset::ends);
        let expected = words.x + width(&text[..129], words.font);
        let found = set[129].frame.x;
        assert_eq!(set[129].text, "X");
        assert!(
            (found - expected).abs() < 0.01,
            "X is drawn at {expected} and selected at {found}"
        );
    }
}
