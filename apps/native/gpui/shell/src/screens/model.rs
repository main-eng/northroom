//! A 3D model, opened. The core draws it (`model::view`) where its still stands
//! (`nr_model_view`), on studio grey centred on the panel colour, and the person turns it with a
//! drag, zooms it with a scroll or pinch, moves it with a drag while Shift is held (or with the
//! right or middle button), and brings it back with a double click.
//!
//! On a Mac the core presents to a layer under the window's view, seen through a hole
//! (`kit::hosted`), as the video preview does; off a Mac this view draws the core's frames. Until
//! the first frame is up, or if the model cannot be drawn, the model's still shows (cached on disk
//! by `model_still` and decoded like any picture, off the UI thread), and a cube glyph in the
//! muted colour while the still is drawn.

use super::{Ask, Screen, on_bubble, on_bubble_over};
use crate::script::probe::Probe;
use gpui::{
    App, Bounds, Context, EventEmitter, FocusHandle, Hitbox, HitboxBehavior, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    PinchEvent, Pixels, Point, Render, ScrollEvent, Styled, Window, canvas,
};
use kit::controls::placed;
use kit::core::{c, rect, text, zeroed};
use kit::draw::fill;
use kit::hosted::HostedView;
use kit::icons::Glyph;
use kit::lists::thumbs;
use kit::nr::*;
use kit::theme::{Token, color, named};
use northroom_core::model_still;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
#[cfg(not(target_os = "macos"))]
use std::sync::Arc;

/// The largest side the still is decoded at, which is its full size.
const STILL_PIXELS: u32 = model_still::SIDE as u32;
/// How much a point of scrolling zooms: a hundred points is about a quarter larger.
const ZOOM_PER_POINT: f32 = 0.0025;
/// A line of a mouse wheel's scroll, in points.
const LINE_POINTS: f32 = 20.0;

/// A drag over the model: where the pointer was, and whether it moves the picture rather than
/// turning the model.
#[derive(Clone, Copy)]
struct Drag {
    last: Point<Pixels>,
    moves: bool,
}

/// The core's view of the open model, and the layer it presents to on a Mac.
struct Turning {
    number: u64,
    path: String,
    hosted: HostedView,
    /// The last size the core was told, in pixels.
    placed: Option<(u32, u32)>,
    /// Off a Mac: the number of the core's last frame, and its image.
    #[cfg(not(target_os = "macos"))]
    drawn: Option<(u64, Arc<gpui::RenderImage>)>,
}

impl Turning {
    fn open(path: &str, window: &mut Window) -> Self {
        let named_path = c(path);
        // SAFETY: a NUL-terminated path.
        let number = unsafe { nr_model_view_open(named_path.as_ptr()) };
        let ground = gpui::Rgba::from(named(&text(&nr_model_view(1.0, 1.0).backdrop)));
        Self {
            number,
            path: path.to_owned(),
            hosted: HostedView::metal(
                window,
                [
                    f64::from(ground.r),
                    f64::from(ground.g),
                    f64::from(ground.b),
                ],
            ),
            placed: None,
            #[cfg(not(target_os = "macos"))]
            drawn: None,
        }
    }

    /// Puts the layer at `stage` (window points) and tells the core its size. On a Mac the
    /// hole is cut once the first frame is up.
    fn place(&mut self, stage: Bounds<Pixels>, shown: NrModelShown, window: &Window) {
        let scale = window.scale_factor();
        let pixels = (
            ((f32::from(stage.size.width) * scale) as u32).max(1),
            ((f32::from(stage.size.height) * scale) as u32).max(1),
        );
        #[cfg(target_os = "macos")]
        if shown.ready {
            let number = self.number;
            kit::hosted::cut(stage, Some(Rc::new(move || frame_shown(number, pixels))));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = shown;
        self.hosted.place(stage, window);
        let layer = self.hosted.layer();
        if cfg!(target_os = "macos") && layer.is_null() {
            return;
        }
        if self.placed != Some(pixels) {
            nr_model_view_place(
                self.number,
                layer,
                pixels.0,
                pixels.1,
                f64::from(stage.size.width),
            );
            self.placed = Some(pixels);
        }
    }

    /// Off a Mac, draws the core's last frame at `stage`.
    #[cfg(not(target_os = "macos"))]
    fn paint(&mut self, stage: Bounds<Pixels>, window: &mut Window) {
        let mut lent: NrModelFrame = zeroed();
        // SAFETY: storage for one frame.
        if unsafe { nr_model_view_frame(self.number, &mut lent) }
            && self
                .drawn
                .as_ref()
                .is_none_or(|(number, _)| *number != lent.number)
        {
            let length = lent.width as usize * lent.height as usize * 4;
            // SAFETY: the core lends `width × height` BGRA pixels until its next call.
            let bgra = unsafe { std::slice::from_raw_parts(lent.bgra, length) }.to_vec();
            if let Some(image) = kit::display::image(lent.width, lent.height, bgra)
                && let Some((_, old)) = self.drawn.replace((lent.number, image))
            {
                let _ = window.drop_image(old);
            }
        }
        if let Some((_, image)) = &self.drawn {
            let _ = window.paint_image(stage, stage, Default::default(), image.clone(), 0, false);
        }
    }
}

impl Drop for Turning {
    /// The core stops presenting before the layer goes (the fields drop after this).
    fn drop(&mut self) {
        nr_model_view_close(self.number);
    }
}

/// What the layer shows, for a window capture: the core keeps its frames during a check.
#[cfg(target_os = "macos")]
fn frame_shown(number: u64, pixels: (u32, u32)) -> Option<kit::hosted::Picture> {
    let mut lent: NrModelFrame = zeroed();
    // SAFETY: storage for one frame.
    if !unsafe { nr_model_view_frame(number, &mut lent) } || (lent.width, lent.height) != pixels {
        return None;
    }
    let length = lent.width as usize * lent.height as usize * 4;
    // SAFETY: the core lends `width × height` BGRA pixels until its next call.
    let bgra = unsafe { std::slice::from_raw_parts(lent.bgra, length) };
    let rgb = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
        .collect();
    Some(kit::hosted::Picture {
        width: lent.width,
        height: lent.height,
        rgb,
        alpha: None,
    })
}

pub struct Model {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    path: String,
    turning: Option<Turning>,
    drag: Rc<Cell<Option<Drag>>>,
}

impl Model {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut model = Self {
            frame: Bounds::default(),
            focus: cx.focus_handle(),
            path: String::new(),
            turning: None,
            drag: Rc::new(Cell::new(None)),
        };
        model.reload(window, cx);
        model
    }

    /// Where the core puts the still and the model (`nr_model_view`), in window points, and the
    /// glyph shown while the still is drawn.
    fn layout(&self) -> (Option<Bounds<Pixels>>, Bounds<Pixels>) {
        let view = nr_model_view(
            f64::from(self.frame.size.width),
            f64::from(self.frame.size.height),
        );
        let at = |placed: &NrRect| {
            kit::core::offset(
                rect(placed),
                f32::from(self.frame.origin.x),
                f32::from(self.frame.origin.y),
            )
        };
        (view.shows.then(|| at(&view.still)), at(&view.glyph))
    }

    fn shown(&self) -> NrModelShown {
        self.turning
            .as_ref()
            .map(|turning| nr_model_view_shown(turning.number))
            .unwrap_or_default()
    }

    fn prepaint(&mut self, window: &mut Window) -> Option<Hitbox> {
        let (stage, _) = self.layout();
        let stage = stage?;
        let shown = self.shown();
        let turning = self.turning.as_mut().filter(|_| !shown.failed)?;
        turning.place(stage, shown, window);
        Some(window.insert_hitbox(stage, HitboxBehavior::Normal))
    }

    /// Whether frames are wanted: while the model moves, is dragged, or has not drawn yet.
    fn wants_frames(&self, shown: NrModelShown) -> bool {
        let waiting = self.turning.is_some() && !shown.ready && !shown.failed;
        shown.moving || self.drag.get().is_some() || waiting
    }

    fn paint(&mut self, hitbox: Option<&Hitbox>, window: &mut Window, cx: &App) {
        let (stage, glyph) = self.layout();
        let shown = self.shown();
        kit::hosted::paint_around(window, self.frame, color(Token::PanelSheet));
        if self.wants_frames(shown) {
            window.request_animation_frame();
        }
        if let (true, false, Some(stage)) = (shown.ready, shown.failed, stage) {
            self.paint_drawn(stage, hitbox, window);
            return;
        }
        let still = model_still::picture(Path::new(&self.path))
            .and_then(|file| thumbs::picture_file(&file.to_string_lossy(), STILL_PIXELS));
        let Some(still) = still else {
            kit::icons::draw(
                window,
                cx,
                Glyph::Cube,
                glyph,
                color(Token::MutedForeground),
            );
            return;
        };
        let Some(stage) = stage else {
            return;
        };
        fill(
            window,
            stage,
            named(&text(&nr_model_view(1.0, 1.0).backdrop)),
        );
        let _ = window.paint_image(stage, stage, gpui::Corners::default(), still, 0, false);
    }

    /// The core's drawing at `stage`, which takes the person's moves.
    fn paint_drawn(&mut self, stage: Bounds<Pixels>, hitbox: Option<&Hitbox>, window: &mut Window) {
        let Some(turning) = self.turning.as_mut() else {
            return;
        };
        #[cfg(not(target_os = "macos"))]
        turning.paint(stage, window);
        if let Some(hitbox) = hitbox {
            listen(turning.number, stage, hitbox, &self.drag, window);
        }
    }
}

/// The person's drags, scrolls and pinches over the model at `stage`, handed to view `number`.
fn listen(
    number: u64,
    stage: Bounds<Pixels>,
    hitbox: &Hitbox,
    drag: &Rc<Cell<Option<Drag>>>,
    window: &mut Window,
) {
    listen_presses(number, hitbox, drag, window);
    listen_drags(number, drag, window);
    on_bubble_over(window, hitbox, move |event: &ScrollEvent, window, _| {
        let delta = event.delta.pixel_delta(gpui::px(LINE_POINTS));
        let factor = (f32::from(delta.y) * ZOOM_PER_POINT).exp();
        zoom(number, stage, event.position, factor);
        window.refresh();
    });
    on_bubble_over(window, hitbox, move |event: &PinchEvent, window, _| {
        zoom(number, stage, event.position, 1.0 + event.delta);
        window.refresh();
    });
}

/// A press starts a drag: a turn, or a move with Shift or another button. A double click
/// brings the model back.
fn listen_presses(
    number: u64,
    hitbox: &Hitbox,
    drag: &Rc<Cell<Option<Drag>>>,
    window: &mut Window,
) {
    let pressed = drag.clone();
    on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, _| {
        if event.button == MouseButton::Left && event.click_count == 2 {
            pressed.set(None);
            nr_model_view_back(number);
            window.refresh();
            return;
        }
        let moves = event.button != MouseButton::Left || event.modifiers.shift;
        pressed.set(Some(Drag {
            last: event.position,
            moves,
        }));
    });
}

/// The drag's moves, wherever the pointer goes, until it is let go of.
fn listen_drags(number: u64, drag: &Rc<Cell<Option<Drag>>>, window: &mut Window) {
    let dragged = drag.clone();
    on_bubble(window, move |event: &MouseMoveEvent, window, _| {
        let Some(held) = dragged.get() else {
            return;
        };
        if event.pressed_button.is_none() {
            dragged.set(None);
            nr_model_view_let_go(number);
            return;
        }
        let across = f64::from(f32::from(event.position.x - held.last.x));
        let down = f64::from(f32::from(event.position.y - held.last.y));
        if held.moves {
            nr_model_view_move(number, across, down);
        } else {
            nr_model_view_turn(number, across, down);
        }
        dragged.set(Some(Drag {
            last: event.position,
            ..held
        }));
        window.refresh();
    });
    let released = drag.clone();
    on_bubble(window, move |_: &MouseUpEvent, window, _| {
        if released.take().is_some() {
            nr_model_view_let_go(number);
            window.refresh();
        }
    });
}

/// Zooms view `number` by `factor` about `at`, a window point over `stage`.
fn zoom(number: u64, stage: Bounds<Pixels>, at: Point<Pixels>, factor: f32) {
    if factor <= 0.0 {
        return;
    }
    nr_model_view_zoom(
        number,
        f64::from(factor),
        f64::from(f32::from(at.x - stage.origin.x)),
        f64::from(f32::from(at.y - stage.origin.y)),
    );
}

impl EventEmitter<Ask> for Model {}

impl Screen for Model {
    /// Reads which model is open from the core, and opens the core's view of it.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = text(&nr_opened_model_path());
        if now != self.path {
            self.path = now;
            self.drag.set(None);
            cx.notify();
        }
        let opened = self.turning.as_ref().map(|turning| turning.path.as_str());
        if opened != Some(self.path.as_str()) {
            self.turning = None;
            if !self.path.is_empty() {
                self.turning = Some(Turning::open(&self.path, window));
            }
        }
    }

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
        if self.focus.is_focused(window) {
            probe.keys = "ModelFileView".to_owned();
        }
    }
}

impl Render for Model {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prepainted = cx.entity();
        let painted = cx.entity();
        placed("model", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .child(
                canvas(
                    move |_, window, cx| prepainted.update(cx, |model, _| model.prepaint(window)),
                    move |_, hitbox, window, cx| {
                        painted.update(cx, |model, cx| model.paint(hitbox.as_ref(), window, cx))
                    },
                )
                .size_full(),
            )
    }
}
