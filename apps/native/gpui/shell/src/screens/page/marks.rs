//! Draws the open page's marks (`NrCardMark`, from `page::layout` and `nr_page_overlay`) the way
//! card marks draw, without a card: glyphs, lines, text in the browser setting or the page's own
//! (`Setting::Page`), fills, to-do boxes, outlines, picture files of the drive, pictures and
//! films at a path (a conversation's attached files, and what an agent shows it did), and
//! diagrams the core drew from their source. Marks are
//! in page points; `origin` is the page's top-left in the window. A session's conversation is
//! drawn with the same marks (`terminal::conversation`).

use gpui::{App, Bounds, Hsla, Pixels, Point, Window, px};
use kit::controls::spinner;
use kit::core::{inset, offset, rect, text};
use kit::draw::{cover, rounded, stroke};
use kit::icons;
use kit::lists::{clips, thumbs};
use kit::nr::*;
use kit::text::{
    Layer, Run, SetLine, Setting, browser_baseline, draw_line, draw_set_lines, draw_word_layer,
    kept_set, metrics, runs_of,
};
use kit::theme::{Face, Token, color, faded, named};
use std::collections::HashMap;
use std::rc::Rc;

fn mark_color(mark: &NrCardMark) -> Hsla {
    faded(named(&text(&mark.color)), mark.opacity)
}

/// The borrowed marks at `marks` (`count` of them), as a slice.
pub fn lent(marks: &NrCardMarks) -> &[NrCardMark] {
    if marks.count == 0 {
        return &[];
    }
    // SAFETY: the core lends `count` marks until its next call for the view.
    unsafe { std::slice::from_raw_parts(marks.marks, marks.count) }
}

/// Words made ready to draw: their runs in colour, set in lines.
struct ReadyWords {
    runs: Vec<Run>,
    lines: Rc<Vec<SetLine>>,
}

/// The words of lent marks made ready to draw, by where they are lent, for a frame that draws
/// the same marks more than once: a conversation is drawn again in each step it fades in over
/// its message box, and what a tool printed can be hundreds of runs. Let go with the frame, since
/// the core lends other words in the same place after it.
#[derive(Default)]
pub struct Ready(HashMap<*const NrCardWords, ReadyWords>);

impl Ready {
    fn of(&mut self, words: &NrCardWords) -> &ReadyWords {
        self.0.entry(std::ptr::from_ref(words)).or_insert_with(|| {
            let runs = runs_of(words, true);
            let lines = kept_set(&runs, words.width as f32, words.wraps);
            ReadyWords { runs, lines }
        })
    }
}

/// Draws `words` offset to `origin`, with lines shaped by `setting`, made `ready` once.
fn words(
    window: &mut Window,
    cx: &mut App,
    words: &NrCardWords,
    origin: Point<Pixels>,
    setting: Setting,
    ready: &mut Ready,
) {
    let (dx, dy) = (f32::from(origin.x), f32::from(origin.y));
    let clip = words.clips.then(|| offset(rect(&words.clip), dx, dy));
    let ReadyWords { runs, lines } = ready.of(words);
    draw_set_lines(
        window,
        cx,
        runs,
        lines,
        words.x as f32 + dx,
        words.top as f32 + dy,
        words.line_height as f32,
        Face::of(&words.line_font),
        setting,
        clip,
    );
}

/// Draws one `layer` of a page mark's `words`, with the page's top-left at `origin`, for a
/// selection to go between the two.
pub fn paint_layer(
    window: &mut Window,
    cx: &mut App,
    words: &NrCardWords,
    origin: Point<Pixels>,
    layer: Layer,
) {
    let (dx, dy) = (f32::from(origin.x), f32::from(origin.y));
    let clip = words.clips.then(|| gpui::ContentMask {
        bounds: offset(rect(&words.clip), dx, dy),
    });
    window.with_content_mask(clip, |window| {
        draw_word_layer(
            window,
            cx,
            &runs_of(words, true),
            words.x as f32 + dx,
            words.top as f32 + dy,
            words.width as f32,
            words.wraps,
            words.line_height as f32,
            Face::of(&words.line_font),
            Setting::Page,
            layer,
        );
    });
}

/// Draws glyph mark `mark` in `frame`. The circle-notch is the busy spinner wherever it is
/// drawn, so it turns (`kit::controls::spinner`): an agent's row while that agent works.
fn glyph(window: &mut Window, cx: &mut App, mark: &NrCardMark, frame: Bounds<Pixels>) {
    let glyph = icons::named(&text(&mark.text)).expect("a glyph mark names its glyph");
    if glyph == icons::Glyph::CircleNotch {
        let (seconds, reduced) = (kit::motion::now(), kit::platform::reduce_motion());
        spinner::paint_in(window, cx, frame, mark_color(mark), seconds, reduced);
    } else {
        icons::draw(window, cx, glyph, frame, mark_color(mark));
    }
}

/// Draws one page mark with the page's top-left at `origin`.
pub fn paint(window: &mut Window, cx: &mut App, mark: &NrCardMark, origin: Point<Pixels>) {
    paint_ready(window, cx, mark, origin, &mut Ready::default());
}

/// `paint`, with words made `ready` once for all the times this frame draws the mark.
pub fn paint_ready(
    window: &mut Window,
    cx: &mut App,
    mark: &NrCardMark,
    origin: Point<Pixels>,
    ready: &mut Ready,
) {
    let (dx, dy) = (f32::from(origin.x), f32::from(origin.y));
    let frame = offset(rect(&mark.frame), dx, dy);
    let radius = mark.radius as f32;
    match mark.kind {
        NrMarkKind::Glyph => glyph(window, cx, mark, frame),
        NrMarkKind::Line => draw_line(
            window,
            cx,
            &text(&mark.text),
            Face::of(&mark.font),
            mark_color(mark),
            f32::from(frame.origin.x),
            f32::from(frame.origin.y),
            f32::from(frame.size.height),
            f32::from(frame.size.width),
            None,
        ),
        NrMarkKind::Words => words(window, cx, &mark.words, origin, Setting::Browser, ready),
        NrMarkKind::PageWords => words(window, cx, &mark.words, origin, Setting::Page, ready),
        NrMarkKind::Fill => rounded(window, frame, mark_color(mark), radius),
        NrMarkKind::TodoBox => {
            let (ascent, descent) = metrics(Face::of(&mark.line_font));
            let baseline = browser_baseline(
                mark.line_top as f32 + dy,
                mark.line_height as f32,
                ascent,
                descent,
                window.scale_factor(),
            );
            let boxed = kit::core::frame(
                f32::from(frame.origin.x),
                baseline - mark.frame.y as f32,
                f32::from(frame.size.width),
                f32::from(frame.size.height),
            );
            if mark.stroke > 0.0 {
                stroke(
                    window,
                    inset(boxed, mark.inset as f32, mark.inset as f32),
                    mark_color(mark),
                    radius,
                    mark.stroke as f32,
                );
            } else {
                rounded(window, boxed, mark_color(mark), radius);
            }
        }
        NrMarkKind::Outline => stroke(window, frame, mark_color(mark), radius, mark.stroke as f32),
        NrMarkKind::PictureFile => picture(
            window,
            &text(&mark.text),
            mark.pixels,
            frame,
            named(&text(&mark.color)),
            radius,
        ),
        NrMarkKind::PictureAt => {
            if let Some(image) = thumbs::picture_file(&text(&mark.text), mark.pixels) {
                cover(window, &image, frame, gpui::Corners::all(px(radius)));
            }
        }
        NrMarkKind::FilmAt => film(window, &text(&mark.text), mark.pixels, frame, radius),
        NrMarkKind::Diagram => diagram(window, &text(&mark.text), frame),
        NrMarkKind::Oval => kit::draw::oval(window, frame, mark_color(mark)),
        other => panic!("the page lays out no {other:?} mark"),
    }
}

/// Draws the diagram the core drew by `key` filling `frame`, drawn as many pixels wide as the
/// frame is on the screen, so it is as sharp as the words beside it. Nothing shows until it is
/// drawn, off the window's thread (`thumbs::diagram`).
fn diagram(window: &mut Window, key: &str, frame: Bounds<Pixels>) {
    let pixels = (f32::from(frame.size.width) * window.scale_factor()).ceil() as u32;
    if let Some(image) = thumbs::diagram(key, pixels.max(1)) {
        cover(window, &image, frame, gpui::Corners::default());
    }
}

/// The steps a playing film's size goes by, so it does not begin again at each new width of a
/// window that is being made wider.
const FILM_STEP: u32 = 256;

/// Draws the film at `path` as it plays, muted and over again (`clips`), at most `pixels` on a
/// side, covering `frame` with corners rounded by `radius`: its first frame until it plays, and
/// where it can't. It plays no larger than it is on the screen, since each of its frames is made
/// anew.
fn film(window: &mut Window, path: &str, pixels: u32, frame: Bounds<Pixels>, radius: f32) {
    let long = f32::from(frame.size.width.max(frame.size.height)) * window.scale_factor();
    let shown = (long.ceil() as u32).max(1).next_multiple_of(FILM_STEP);
    let playing = clips::frame(path, pixels.min(shown));
    if let Some(image) = playing.or_else(|| thumbs::film_file(path, pixels)) {
        cover(window, &image, frame, gpui::Corners::all(px(radius)));
    }
}

/// Draws picture file `id`, at most `pixels` on a side, filling `frame` on `ground` with
/// corners rounded by `radius`.
pub fn picture(
    window: &mut Window,
    id: &str,
    pixels: u32,
    frame: Bounds<Pixels>,
    ground: Hsla,
    radius: f32,
) {
    rounded(window, frame, ground, radius);
    if let Some(image) = thumbs::picture(id, pixels, false) {
        cover(window, &image, frame, gpui::Corners::all(px(radius)));
    }
}

/// The background under a field's text: the slot's own background or the panel's.
pub fn ground(name: Option<&str>) -> Hsla {
    name.map_or(color(Token::Panel), kit::theme::named)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lent(text: &str) -> NrText {
        NrText {
            bytes: text.as_ptr(),
            length: text.len(),
        }
    }

    fn mono() -> NrCardFont {
        NrCardFont {
            size: 13.0,
            weight: 400.0,
            mono: true,
            slanted: false,
            tabular: false,
        }
    }

    fn coloured(text: &str, color: &str) -> NrCardRun {
        NrCardRun {
            text: lent(text),
            font: mono(),
            color: lent(color),
            opacity: 1.0,
            strike: false,
            code: false,
            underline: lent(""),
            underline_opacity: 0.0,
            space: 0.0,
            tracking: 0.0,
        }
    }

    fn block(runs: &[NrCardRun]) -> NrCardWords {
        NrCardWords {
            x: 0.0,
            top: 0.0,
            width: 700.0,
            wraps: false,
            line_height: 20.0,
            line_font: mono(),
            tab_spaces: 0,
            clips: false,
            clip: NrRect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            runs: runs.as_ptr(),
            run_count: runs.len(),
        }
    }

    #[test]
    fn a_block_drawn_in_every_step_of_a_fade_is_made_ready_once() {
        let runs = [
            coloured("1 ", "#f0a050"),
            coloured("WATCH took 978.662708ms\n", "#a0c8ff"),
            coloured("1 ", "#f0a050"),
        ];
        let (block, other) = (block(&runs), block(&runs[..1]));
        let mut ready = Ready::default();
        let made = ready.of(&block);
        assert_eq!((made.runs.len(), made.lines.len()), (3, 2));
        assert_ne!(made.runs[0].color, made.runs[1].color);
        let first = made.runs.as_ptr();
        // Another block among them has words of its own.
        assert_eq!(ready.of(&other).runs.len(), 1);
        for _ in 0..24 {
            assert_eq!(ready.of(&block).runs.as_ptr(), first);
        }
        assert_eq!(ready.0.len(), 2);
    }
}
