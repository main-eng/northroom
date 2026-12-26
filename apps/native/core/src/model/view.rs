//! An opened model the person turns, zooms and moves. One thread reads the model, puts it on
//! the GPU and draws it whenever its look changes or moves on its own (a spin let go of, a way
//! back), at the screen's pace: on a Mac into the layer the shell keeps under its window (as the
//! video preview presents), elsewhere into a picture the shell draws in its own frame. The shell
//! never waits on it; it hands over the person's moves (`View::turn`, `View::zoom`, …) and reads
//! whether the first frame is up (`View::state`), showing the model's still until then.

use super::draw::{self, Canvas, Model, Renderer};
use super::look::Look;
use crate::Relock;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Off a Mac nothing paces the thread, so a moving model is drawn at most this often.
#[cfg(not(target_os = "macos"))]
const FRAME: Duration = Duration::from_millis(16);
/// How long to wait before drawing again when the layer gave no drawable, as when the window
/// is covered.
#[cfg(target_os = "macos")]
const RETRY: Duration = Duration::from_millis(100);
/// The longest step a look moves on its own in one frame, so a stall doesn't jump it.
const LONGEST_STEP_SECONDS: f32 = 0.05;

/// A drawn frame, for the shell to draw off a Mac and for a check's window captures: its size
/// in pixels, BGRA with the studio's grey behind, and its number among the frames drawn.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub number: u64,
}

/// What the shell reads of a view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The first frame is up, so the still can go.
    pub ready: bool,
    /// The model could not be drawn; its still (or its glyph) stays.
    pub failed: bool,
    /// It moves on its own and wants frames.
    pub moving: bool,
}

struct State {
    look: Look,
    /// The Mac's layer, once the shell has one.
    layer: Option<usize>,
    /// The stage in pixels, and its side in points.
    size: (u32, u32),
    side: f32,
    /// Something changed that has not been drawn.
    changed: bool,
    stop: bool,
    shown: Shown,
    /// The last frame, off a Mac or in a check that saves pictures.
    frame: Option<Arc<Frame>>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    /// When the view opened: the clock the look's motion is counted on.
    opened: Instant,
}

impl Shared {
    fn now(&self) -> f64 {
        self.opened.elapsed().as_secs_f64()
    }

    /// Changes the state and wakes the thread to draw.
    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.relock();
        change(&mut state);
        state.changed = true;
        self.wake.notify_one();
    }
}

pub struct View {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// What the thread draws next.
struct Work {
    look: Look,
    size: (u32, u32),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    layer: Option<usize>,
}

impl View {
    /// Starts reading and drawing the model at `path`.
    pub fn open(path: &Path) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                look: Look::rest(),
                layer: None,
                size: (0, 0),
                side: 1.0,
                changed: true,
                stop: false,
                shown: Shown::default(),
                frame: None,
            }),
            wake: Condvar::new(),
            opened: Instant::now(),
        });
        let running = shared.clone();
        let path = path.to_path_buf();
        let thread = std::thread::Builder::new()
            .name("model view".into())
            .spawn(move || run(&path, &running))
            .ok();
        Self { shared, thread }
    }

    /// Draws into `layer` (a `CAMetalLayer` the shell keeps alive until `stop`) on a Mac, null
    /// elsewhere, `width` × `height` pixels for a stage `side` points across.
    pub fn place(&self, layer: *mut std::ffi::c_void, width: u32, height: u32, side: f32) {
        self.shared.change(|state| {
            state.layer = (!layer.is_null()).then_some(layer as usize);
            state.size = (width, height);
            state.side = side;
        });
    }

    /// A drag of `across` and `down` points turns the model.
    pub fn turn(&self, across: f32, down: f32) {
        let now = self.shared.now();
        self.shared.change(|state| {
            let side = state.side;
            state.look.drag_turn(across, down, side, now);
        });
    }

    /// A drag with a modifier moves the picture.
    pub fn move_by(&self, across: f32, down: f32) {
        self.shared.change(|state| {
            let side = state.side;
            state.look.drag_move(across, down, side);
        });
    }

    /// The drag ends; a turn still moving spins on.
    pub fn let_go(&self) {
        let now = self.shared.now();
        self.shared.change(|state| state.look.let_go(now));
    }

    /// Zooms by `factor` about the point `x`, `y` points from the stage's top left.
    pub fn zoom(&self, factor: f32, x: f32, y: f32) {
        self.shared.change(|state| {
            let side = state.side.max(1.0);
            let at = [x / side * 2.0 - 1.0, 1.0 - y / side * 2.0];
            state.look.zoom_by(factor, at);
        });
    }

    /// Back to the still's view.
    pub fn go_back(&self) {
        self.shared.change(|state| state.look.go_back());
    }

    pub fn shown(&self) -> Shown {
        let state = self.shared.state.relock();
        Shown {
            moving: state.look.moving(),
            ..state.shown
        }
    }

    /// The last frame drawn, off a Mac or in a check that saves pictures.
    pub fn frame(&self) -> Option<Arc<Frame>> {
        self.shared.state.relock().frame.clone()
    }

    /// Stops drawing and waits for the thread, so the layer can go.
    pub fn stop(mut self) {
        self.shared.change(|state| state.stop = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.shared.change(|state| state.stop = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Whether frames are kept for a check's window captures.
fn keeps_frames() -> bool {
    cfg!(not(target_os = "macos")) || crate::script::get().picture_path("model").is_some()
}

fn run(path: &Path, shared: &Shared) {
    let mut drawing = match crate::contained::contained(|| Drawing::open(path)) {
        Some(Ok(drawing)) => drawing,
        Some(Err(why)) => return fail(shared, path, &why),
        None => return fail(shared, path, "its reader stopped"),
    };
    let mut last = Instant::now();
    while let Some(work) = next_work(shared, &mut last) {
        if let Err(why) = drawing.show(shared, &work) {
            fail(shared, path, &why);
            return;
        }
    }
}

fn fail(shared: &Shared, path: &Path, why: &str) {
    crate::diagnostics::write_with(
        crate::diagnostics::Level::Warn,
        "an opened model could not be drawn",
        &serde_json::json!({ "model": path.to_string_lossy(), "why": why }),
    );
    shared.state.relock().shown.failed = true;
    crate::notify_shown();
}

/// Waits for something to draw: a change, or a look that moves on its own. `None` once the
/// view is stopped. `last` is when the look last moved on.
fn next_work(shared: &Shared, last: &mut Instant) -> Option<Work> {
    let mut state = shared.state.relock();
    loop {
        if state.stop {
            return None;
        }
        let placed = state.size.0 > 0
            && state.size.1 > 0
            && (cfg!(not(target_os = "macos")) || state.layer.is_some());
        if placed && (state.changed || state.look.moving()) {
            break;
        }
        state = shared
            .wake
            .wait(state)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *last = Instant::now();
    }
    #[cfg(not(target_os = "macos"))]
    if !state.changed {
        let (waited, _) = shared
            .wake
            .wait_timeout(state, FRAME.saturating_sub(last.elapsed()))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state = waited;
    }
    let seconds = last.elapsed().as_secs_f32().min(LONGEST_STEP_SECONDS);
    *last = Instant::now();
    state.look.step(seconds);
    state.changed = false;
    Some(Work {
        look: state.look,
        size: state.size,
        layer: state.layer,
    })
}

/// What the thread draws with: the model on the GPU, and where it is drawn.
struct Drawing {
    renderer: &'static Renderer,
    model: Model,
    /// On a Mac, what the layer's frames are drawn into before they are resolved.
    #[cfg(target_os = "macos")]
    canvas: Option<Canvas>,
    #[cfg(target_os = "macos")]
    screen: Option<Screen>,
    /// Off a Mac, or in a check, the texture each frame is drawn into and read back from.
    picture: Option<(wgpu::Texture, Canvas)>,
    frames: u64,
}

#[cfg(target_os = "macos")]
struct Screen {
    surface: wgpu::Surface<'static>,
    layer: usize,
    size: (u32, u32),
}

/// The studio's grey a model stands on, as the target holds it: sRGB-encoded.
fn ground() -> wgpu::Color {
    let grey = crate::deck::Colour::hex(crate::board::face::MODEL_BACKDROP.name())
        .unwrap_or(crate::deck::Colour::opaque(212, 212, 212));
    wgpu::Color {
        r: f64::from(grey.red) / 255.0,
        g: f64::from(grey.green) / 255.0,
        b: f64::from(grey.blue) / 255.0,
        a: 1.0,
    }
}

impl Drawing {
    fn open(path: &Path) -> Result<Self, String> {
        let scene = super::scene(path).map_err(|why| why.0)?;
        let renderer = draw::shared()?;
        Ok(Self {
            model: renderer.upload(&scene),
            renderer,
            #[cfg(target_os = "macos")]
            canvas: None,
            #[cfg(target_os = "macos")]
            screen: None,
            picture: None,
            frames: 0,
        })
    }

    fn show(&mut self, shared: &Shared, work: &Work) -> Result<(), String> {
        // A check's capture shows the look even while the window is covered and the layer
        // takes no frame, so the frame is kept before it is presented.
        if keeps_frames() {
            let frame = self.draw_frame(work)?;
            shared.state.relock().frame = Some(Arc::new(frame));
            if cfg!(not(target_os = "macos")) {
                crate::notify_shown();
            }
        }
        // The model shows once a frame is up: presented to the layer, or kept to be drawn.
        #[cfg(target_os = "macos")]
        if !self.present(shared, work)? && !keeps_frames() {
            return Ok(());
        }
        let first = {
            let mut state = shared.state.relock();
            !std::mem::replace(&mut state.shown.ready, true)
        };
        if first {
            crate::notify_shown();
        }
        Ok(())
    }

    /// Draws the frame into a texture of its own and reads it back, as BGRA.
    fn draw_frame(&mut self, work: &Work) -> Result<Frame, String> {
        let gpu = self.renderer.gpu().clone();
        if self
            .picture
            .as_ref()
            .is_none_or(|(_, canvas)| canvas.size != work.size)
        {
            let texture = draw::target(&gpu, work.size, draw::PICTURE);
            let canvas = self.renderer.canvas(work.size, draw::PICTURE);
            self.picture = Some((texture, canvas));
        }
        let (texture, canvas) = self.picture.as_ref().expect("made above");
        let view = texture.create_view(&Default::default());
        let commands = self
            .renderer
            .draw(&self.model, &work.look, canvas, &view, ground());
        let mut bgra = draw::read_back(&gpu, texture, work.size, commands)?;
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        self.frames += 1;
        Ok(Frame {
            width: work.size.0,
            height: work.size.1,
            bgra,
            number: self.frames,
        })
    }

    /// Presents the frame to the layer; `false` when the layer took none this time.
    #[cfg(target_os = "macos")]
    fn present(&mut self, shared: &Shared, work: &Work) -> Result<bool, String> {
        let Some(layer) = work.layer else {
            return Ok(false);
        };
        let gpu = self.renderer.gpu().clone();
        if self
            .screen
            .as_ref()
            .is_none_or(|screen| screen.layer != layer)
        {
            // SAFETY: the shell keeps the layer alive until it stops this view, which joins
            // this thread first.
            let surface = unsafe {
                crate::preview::present::layer_surface(
                    &gpu.instance,
                    layer as *mut std::ffi::c_void,
                )
            }?;
            self.screen = Some(Screen {
                surface,
                layer,
                size: (0, 0),
            });
        }
        let screen = self.screen.as_mut().expect("made above");
        if screen.size != work.size {
            configure(&screen.surface, &gpu, work.size)?;
            screen.size = work.size;
        }
        let texture = match screen.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                screen.size = (0, 0);
                shared.state.relock().changed = true;
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                std::thread::sleep(RETRY);
                shared.state.relock().changed = true;
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("the model's layer was refused".to_owned());
            }
        };
        let view = texture.texture.create_view(&Default::default());
        if self
            .canvas
            .as_ref()
            .is_none_or(|canvas| canvas.size != work.size)
        {
            self.canvas = Some(self.renderer.canvas(work.size, draw::SURFACE));
        }
        let canvas = self.canvas.as_ref().expect("made above");
        let commands = self
            .renderer
            .draw(&self.model, &work.look, canvas, &view, ground());
        {
            let _drawing = crate::drawing();
            gpu.queue.submit([commands]);
        }
        gpu.queue.present(texture);
        Ok(true)
    }
}

#[cfg(target_os = "macos")]
fn configure(
    surface: &wgpu::Surface<'_>,
    gpu: &northroom_media::gpu::Gpu,
    size: (u32, u32),
) -> Result<(), String> {
    let mut config = surface
        .get_default_config(&gpu.adapter, size.0, size.1)
        .ok_or_else(|| "the model's layer is not usable on this GPU".to_owned())?;
    config.format = draw::SURFACE;
    config.color_space = wgpu::SurfaceColorSpace::Srgb;
    config.desired_maximum_frame_latency = 1;
    config.present_mode = wgpu::PresentMode::Fifo;
    config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
    let _alone = crate::reconfiguring();
    surface.configure(&gpu.device, &config);
    Ok(())
}
