//! The scene's own thread. It draws whenever the window changes (`View::place`) and, while the
//! scene moves, at `PACE`. On a Mac it draws into the layer the shell keeps under its window, so
//! the picture lives without the shell drawing anything again. A window of the other systems has
//! no place for a layer, so there each frame is read back for the shell to paint first in its own
//! (`View::on_frame`, `View::take`): the same frame, by the same shader. The next is not begun
//! until the shell took the last, so a window nobody sees costs nothing.

use super::title::{self, Act, Named, Reel};
use super::{numbers, Air, Art, Laid, Moment, Renderer, Room, Stage, SURFACE};
use crate::model::draw::ReadBack;
use crate::Relock;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Rain and light at this pace look alive, at half of what a screen's own would cost.
const PACE: Duration = Duration::from_millis(33);
/// While the picture follows the pointer it is drawn at the screen's pace, or the eye sees steps.
const FOLLOWING_PACE: Duration = Duration::from_millis(15);
/// The most pixels a frame has that the shell paints while the scene moves. Every one is copied to
/// the processor and back, which at this many costs about a quarter of one core: a larger window
/// is on a screen dense enough that its painting still looks sharp.
const MOST_MOVING: f32 = 2560.0 * 1600.0;
/// How much of the way to the pointer the picture goes in a second, and what is close enough.
const FOLLOWS: f32 = 3.2;
const ARRIVED: f32 = 0.002;
/// How long to wait before drawing again when the layer gave no drawable, as when the window
/// is covered.
#[cfg(target_os = "macos")]
const RETRY: Duration = Duration::from_millis(250);

/// A drawn frame, for the shell to paint or for a check's window captures: BGRA in the window's
/// colour space.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Default)]
struct State {
    /// The layer's address, once the shell has one.
    layer: Option<usize>,
    stage: Stage,
    /// Art not on the GPU yet.
    art: Option<Art>,
    /// What is in the air now, over the art there is.
    air: Option<Air>,
    /// Nothing is to show until there is other art.
    bare: bool,
    /// Where the pointer is, from the window's middle, -1 to 1 each way.
    pointer: [f32; 2],
    /// What the first run has the scene do, and whether the person wants it still.
    act: (Act, bool),
    /// Another picture was asked for, so the name in this one goes.
    leaving: bool,
    /// The words of the picture there is, for a window of another size.
    named: Option<Named>,
    /// The shell paints the frames.
    paints: bool,
    /// There is no GPU here but a processor that acts as one: rain drawn on it would take most of
    /// it, so the scene stands still.
    slow: bool,
    /// Something in it is on its way (`Reel::moving`).
    playing: bool,
    changed: bool,
    /// What it was told last is being drawn.
    drawing: bool,
    stop: bool,
    ready: bool,
    failed: bool,
    frame: Option<Arc<Frame>>,
    /// The frame read back for the shell, until it takes it.
    painted: Option<Frame>,
}

impl State {
    fn moves(&self) -> bool {
        self.stage.moves && !self.slow
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    /// Called on the scene's thread once a frame is there to `take`; none where frames go into a
    /// layer.
    on_frame: Option<fn()>,
}

impl Shared {
    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.relock();
        change(&mut state);
        state.changed = true;
        self.wake.notify_one();
    }
}

/// The window's scene.
pub struct View {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl View {
    /// Starts the scene's thread, which waits for `wear` and `place`. With `on_frame` the shell
    /// paints the frames itself, and is told of each.
    pub fn open(on_frame: Option<fn()>) -> Self {
        let shared = Arc::new(Shared {
            on_frame,
            ..Shared::default()
        });
        shared.state.relock().paints = on_frame.is_some();
        let running = shared.clone();
        let thread = std::thread::Builder::new()
            .name("scene".into())
            .spawn(move || run(&running))
            .ok();
        if thread.is_none() {
            fail(&shared, "its thread did not start");
        }
        Self { shared, thread }
    }

    /// Shows `art`; what showed before stays until it is up.
    pub fn wear(&self, art: Art) {
        self.shared.change(|state| {
            state.art = Some(art);
            state.air = None;
            state.bare = false;
        });
    }

    /// The day went on: the same pictures under another `air`.
    pub fn pass(&self, air: Air) {
        self.shared.change(|state| match &mut state.art {
            Some(art) => art.air = air,
            None => state.air = Some(air),
        });
    }

    /// Has the scene there for `act` (`title`), at once where the person wants it `calm`.
    pub fn play(&self, act: Act, calm: bool) {
        let same = self.shared.state.relock().act == (act, calm);
        if !same {
            self.shared.change(|state| state.act = (act, calm));
        }
    }

    /// Another picture is being read, so the name in this one goes.
    pub fn leave(&self) {
        self.shared.change(|state| state.leaving = true);
    }

    /// The words of the picture there is, set anew for a window of another size.
    pub fn name(&self, named: Named) {
        self.shared.change(|state| match &mut state.art {
            Some(art) => art.named = named,
            None => state.named = Some(named),
        });
    }

    /// Shows nothing: the picture could not be read, and the one before it is another skin's.
    pub fn bare(&self) {
        self.shared.change(|state| {
            state.art = None;
            state.air = None;
            state.bare = true;
        });
        crate::notify_shown();
    }

    /// Draws `stage` into `layer`, a `CAMetalLayer` the shell keeps alive until this view stops.
    pub fn place(&self, layer: *mut std::ffi::c_void, stage: Stage) {
        let layer = (!layer.is_null()).then_some(layer as usize);
        let same = {
            let state = self.shared.state.relock();
            state.layer == layer && state.stage == stage
        };
        if !same {
            self.shared.change(|state| {
                state.layer = layer;
                state.stage = stage;
            });
        }
    }

    /// The pointer is at `x`, `y` from the window's middle, -1 to 1 each way.
    pub fn point(&self, x: f32, y: f32) {
        let pointer = [x, y].map(|at| {
            if at.is_finite() {
                at.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        });
        let mut state = self.shared.state.relock();
        if state.pointer != pointer {
            state.pointer = pointer;
            self.shared.wake.notify_one();
        }
    }

    /// Its first frame is up, so the shell can leave its own frame clear over it.
    pub fn ready(&self) -> bool {
        let state = self.shared.state.relock();
        state.ready && !state.bare
    }

    /// It cannot be drawn here; the shell draws the picture itself.
    pub fn failed(&self) -> bool {
        self.shared.state.relock().failed
    }

    /// The frame drawn since the last call, for the shell to paint.
    pub fn take(&self) -> Option<Frame> {
        let taken = self.shared.state.relock().painted.take();
        if taken.is_some() {
            self.shared.wake.notify_one();
        }
        taken
    }

    /// The last frame, in a check that saves pictures.
    pub fn frame(&self) -> Option<Arc<Frame>> {
        self.shared.state.relock().frame.clone()
    }

    /// Everything it was told is in its last frame.
    pub fn settled(&self) -> bool {
        let state = self.shared.state.relock();
        // What the shell paints itself it takes as it draws the picture.
        let kept = self.shared.on_frame.is_some() || state.frame.is_some();
        let shown = state.bare || (state.ready && kept);
        let done = !state.changed && !state.drawing && !state.playing;
        state.failed || (shown && done)
    }

    fn end(&mut self) {
        self.shared.change(|state| state.stop = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for View {
    /// Waits for the thread, so the layer can go after this.
    fn drop(&mut self) {
        self.end();
    }
}

/// Whether frames are kept for a check's window captures.
fn keeps_frames() -> bool {
    crate::script::get().picture_path("scene").is_some()
}

/// What the thread draws next.
struct Work {
    #[cfg(target_os = "macos")]
    layer: Option<usize>,
    stage: Stage,
    art: Option<Art>,
    air: Option<Air>,
    named: Option<Named>,
    bare: bool,
    moment: Moment,
}

/// The scene's clock: it stands still while the scene does, so rain goes on from where it was.
struct Clock {
    last: Instant,
    moment: Moment,
    /// The first run's moves, which go by the time since `began`.
    reel: Reel,
    began: Instant,
}

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            last: now,
            moment: Moment::default(),
            reel: Reel::default(),
            began: now,
        }
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    /// Moves on to now, the picture part of the way to `pointer`. Whether it is still on its way.
    fn step(&mut self, pointer: [f32; 2], moves: bool) -> bool {
        let seconds = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        if !moves {
            return false;
        }
        self.moment.seconds += seconds;
        let share = 1.0 - (-FOLLOWS * seconds).exp();
        for (at, to) in self.moment.pointer.iter_mut().zip(pointer) {
            *at += (to - *at) * share;
        }
        self.following(pointer)
    }

    fn following(&self, pointer: [f32; 2]) -> bool {
        self.moment
            .pointer
            .iter()
            .zip(pointer)
            .any(|(at, to)| (to - at).abs() > ARRIVED)
    }
}

fn run(shared: &Shared) {
    let mut drawing = match Renderer::new() {
        Ok(renderer) => Drawing::with(renderer),
        Err(why) => return fail(shared, &why),
    };
    shared.state.relock().slow = drawing.is_slow();
    let mut clock = Clock::new();
    while let Some(work) = next_work(shared, &mut clock) {
        if let Err(why) = drawing.show(shared, &mut clock, work) {
            return fail(shared, &why);
        }
    }
}

fn fail(shared: &Shared, why: &str) {
    crate::diagnostics::write_with(
        crate::diagnostics::Level::Warn,
        "the skin's scene could not be drawn",
        &serde_json::json!({ "why": why }),
    );
    shared.state.relock().failed = true;
    crate::skin::refuse_scenes();
    crate::notify_shown();
}

/// How long from `now` until the next frame is due: none when there is something new to draw, and `None`
/// when nothing is due until something changes.
fn due(state: &State, clock: &Clock, now: Instant) -> Option<Duration> {
    if state.stage.width == 0 || state.stage.height == 0 {
        return None;
    }
    if state.changed {
        return Some(Duration::ZERO);
    }
    if state.painted.is_some() {
        // Another would only take its place unseen.
        return None;
    }
    // A frame the shell paints costs as much again each time, so the pointer has no pace of its own.
    let follows = !state.paints && clock.following(state.pointer);
    let pace = if clock.reel.moving() || follows {
        FOLLOWING_PACE
    } else {
        PACE
    };
    let moves = state.moves() || clock.reel.moving();
    moves.then(|| pace.saturating_sub(now.saturating_duration_since(clock.last)))
}

/// Waits for something to draw: a change now, or the next frame of a scene that moves. `None`
/// once the view is stopped.
fn next_work(shared: &Shared, clock: &mut Clock) -> Option<Work> {
    let mut state = shared.state.relock();
    loop {
        if state.stop {
            return None;
        }
        state = match due(&state, clock, Instant::now()) {
            Some(Duration::ZERO) => break,
            Some(left) => {
                let waited = shared.wake.wait_timeout(state, left);
                waited.unwrap_or_else(std::sync::PoisonError::into_inner).0
            }
            None => {
                let woken = shared.wake.wait(state);
                woken.unwrap_or_else(std::sync::PoisonError::into_inner)
            }
        };
    }
    // The next frame of a scene that moves is nothing new to wait for.
    state.drawing = std::mem::take(&mut state.changed);
    clock.step(state.pointer, state.moves());
    let now = clock.now();
    let (act, calm) = state.act;
    clock.reel.play(act, calm, now);
    if std::mem::take(&mut state.leaving) {
        clock.reel.leave(now);
    }
    Some(Work {
        #[cfg(target_os = "macos")]
        layer: state.layer,
        stage: state.stage.clone(),
        art: state.art.take(),
        air: state.air.take(),
        named: state.named.take(),
        bare: state.bare,
        moment: clock.moment,
    })
}

/// `stage` with no more than `MOST_MOVING` pixels, or `None` when it has no more.
fn in_fewer_pixels(stage: &Stage) -> Option<Stage> {
    let share = (MOST_MOVING / (stage.width as f32 * stage.height as f32)).sqrt();
    if share >= 1.0 {
        return None;
    }
    let mut fewer = stage.clone();
    fewer.width = (stage.width as f32 * share) as u32;
    fewer.height = (stage.height as f32 * share) as u32;
    fewer.scale *= share;
    for pane in &mut fewer.panes {
        for side in [
            &mut pane.x,
            &mut pane.y,
            &mut pane.width,
            &mut pane.height,
            &mut pane.radius,
        ] {
            *side *= share;
        }
    }
    Some(fewer)
}

/// What the thread draws with.
pub(super) struct Drawing {
    renderer: Renderer,
    /// Where frames for the shell are drawn and read back.
    read_back_into: Option<ReadBack>,
    uniforms: wgpu::Buffer,
    laid: Option<Laid>,
    room: Option<Room>,
    /// While the first run lasts.
    title: Option<title::Stage>,
    #[cfg(target_os = "macos")]
    screen: Option<Screen>,
}

#[cfg(target_os = "macos")]
struct Screen {
    surface: wgpu::Surface<'static>,
    layer: usize,
    size: (u32, u32),
}

impl Drawing {
    pub(super) fn with(renderer: Renderer) -> Self {
        Self {
            uniforms: renderer.uniforms(),
            renderer,
            read_back_into: None,
            laid: None,
            room: None,
            title: None,
            #[cfg(target_os = "macos")]
            screen: None,
        }
    }

    fn is_slow(&self) -> bool {
        self.renderer.gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu
    }

    fn show(&mut self, shared: &Shared, clock: &mut Clock, work: Work) -> Result<(), String> {
        let shown = self.show_work(shared, clock, work);
        shared.state.relock().drawing = false;
        shown
    }

    fn show_work(&mut self, shared: &Shared, clock: &mut Clock, work: Work) -> Result<(), String> {
        if work.bare {
            // What it drew before is another skin's, and must not come back.
            self.laid = None;
            let mut state = shared.state.relock();
            state.ready = false;
            state.frame = None;
            state.painted = None;
            return Ok(());
        }
        if let Some(art) = &work.art {
            self.keep_last(&clock.reel, &work);
            self.laid = self.renderer.lay(art);
            self.room = None;
            if self.laid.is_none() {
                return Err("the picture is not one this GPU takes".to_owned());
            }
            clock.reel.wear(clock.now());
        }
        clock.reel.step(clock.now());
        self.set_stage(&clock.reel);
        let Some(mut laid) = self.laid.take() else {
            return Ok(());
        };
        if let Some(air) = &work.air {
            laid.air.clone_from(air);
        }
        if let Some(named) = &work.named {
            laid.words = self.renderer.set(named);
        }
        let shown = self.show_laid(shared, &clock.reel, &laid, &work);
        self.laid = Some(laid);
        if !shown? {
            return Ok(());
        }
        let first = {
            let mut state = shared.state.relock();
            state.playing = clock.reel.moving();
            !std::mem::replace(&mut state.ready, true)
        };
        if first {
            crate::notify_shown();
        } else if let Some(told) = shared.on_frame {
            told();
        }
        Ok(())
    }

    /// What the first run draws with is there while it lasts, and the picture before this one
    /// while this one arrives.
    pub(super) fn set_stage(&mut self, reel: &Reel) {
        if !reel.plays() {
            self.title = None;
        } else if self.title.is_none() {
            self.title = Some(self.renderer.stage());
        }
        if let Some(title) = self.title.as_mut().filter(|_| !reel.arriving()) {
            title.was = None;
        }
    }

    /// Keeps the frame there is, for the next picture to arrive over.
    fn keep_last(&mut self, reel: &Reel, work: &Work) {
        let Some(laid) = self.laid.take().filter(|_| self.title.is_some()) else {
            return;
        };
        self.ready(&laid, &work.stage, work.moment);
        let last = self.renderer.canvas((work.stage.width, work.stage.height));
        let commands = self.commands(reel, &laid, &last);
        {
            let _drawing = crate::drawing();
            self.renderer.gpu.queue.submit([commands]);
        }
        if let Some(title) = &mut self.title {
            title.was = Some(last);
        }
    }

    /// What draws `laid` into `target`, after `ready`.
    fn commands(
        &self,
        reel: &Reel,
        laid: &Laid,
        target: &wgpu::TextureView,
    ) -> wgpu::CommandBuffer {
        let room = self.room.as_ref().expect("made by `ready`");
        let title = self.title.as_ref();
        let bound = title.map(|title| title.bind(&self.renderer, reel, &laid.words));
        let titled = title.map(|title| &title.pipeline).zip(bound.as_ref());
        self.renderer.draw(room, titled, target)
    }

    /// Draws the frame where it shows; `false` when it shows nowhere yet.
    fn show_laid(
        &mut self,
        shared: &Shared,
        reel: &Reel,
        laid: &Laid,
        work: &Work,
    ) -> Result<bool, String> {
        if shared.on_frame.is_some() {
            let moves = work.stage.moves && !self.is_slow() && !reel.plays();
            let fewer = moves.then(|| in_fewer_pixels(&work.stage)).flatten();
            let stage = fewer.as_ref().unwrap_or(&work.stage);
            let frame = self.read_back(reel, laid, stage, work.moment)?;
            shared.state.relock().painted = Some(frame);
            return Ok(true);
        }
        // A check's capture shows the scene even while the window is covered and the layer takes
        // no frame, so the frame is kept before it is presented.
        let keeps = keeps_frames();
        if keeps {
            let frame = self.film(reel, laid, &work.stage, work.moment)?;
            let mut state = shared.state.relock();
            state.frame = Some(Arc::new(frame));
            // The layer of a window nobody sees takes none, and a check's is one.
            state.drawing = false;
        }
        #[cfg(target_os = "macos")]
        if self.present(shared, reel, laid, work)? {
            return Ok(true);
        }
        Ok(keeps)
    }

    /// Hands the GPU the frame's numbers, and room of its size.
    fn ready(&mut self, laid: &Laid, stage: &Stage, moment: Moment) {
        let size = (stage.width, stage.height);
        let shrinks = stage.glass.shrinks();
        let fits = |room: &Room| (room.size, room.shrinks) == (size, shrinks);
        if !self.room.as_ref().is_some_and(fits) {
            let room = self.renderer.room(laid, &self.uniforms, size, shrinks);
            self.room = Some(room);
        }
        let bytes: Vec<u8> = numbers(laid, stage, moment)
            .iter()
            .flat_map(|number| number.to_le_bytes())
            .collect();
        let queue = &self.renderer.gpu.queue;
        queue.write_buffer(&self.uniforms, 0, &bytes);
    }

    /// The frame for the shell to paint. What it is drawn and copied into is kept: it is as large
    /// as the window, and there may be another in a thirtieth of a second.
    fn read_back(
        &mut self,
        reel: &Reel,
        laid: &Laid,
        stage: &Stage,
        moment: Moment,
    ) -> Result<Frame, String> {
        self.ready(laid, stage, moment);
        let size = (stage.width, stage.height);
        let gpu = self.renderer.gpu.clone();
        let kept = self
            .read_back_into
            .take()
            .filter(|kept| kept.size() == size);
        let kept = kept.unwrap_or_else(|| ReadBack::new(&gpu, size, SURFACE));
        let commands = self.commands(reel, laid, kept.target());
        let bgra = kept.read(&gpu, commands)?;
        self.read_back_into = Some(kept);
        Ok(Frame {
            width: size.0,
            height: size.1,
            bgra,
        })
    }

    /// The everyday frame, read back.
    #[cfg(test)]
    pub(super) fn frame(
        &mut self,
        laid: &Laid,
        stage: &Stage,
        moment: Moment,
    ) -> Result<Frame, String> {
        self.film(&Reel::default(), laid, stage, moment)
    }

    /// The frame as `reel` has it, read back.
    pub(super) fn film(
        &mut self,
        reel: &Reel,
        laid: &Laid,
        stage: &Stage,
        moment: Moment,
    ) -> Result<Frame, String> {
        self.ready(laid, stage, moment);
        let size = (stage.width, stage.height);
        let gpu = &self.renderer.gpu;
        let target = crate::model::draw::target(gpu, size, SURFACE);
        let commands = self.commands(reel, laid, &target.create_view(&Default::default()));
        let bgra = crate::model::draw::read_back(gpu, &target, size, commands)?;
        Ok(Frame {
            width: size.0,
            height: size.1,
            bgra,
        })
    }

    /// Presents the frame to the layer; `false` when the layer took none this time.
    #[cfg(target_os = "macos")]
    fn present(
        &mut self,
        shared: &Shared,
        reel: &Reel,
        laid: &Laid,
        work: &Work,
    ) -> Result<bool, String> {
        let Some(layer) = work.layer else {
            return Ok(false);
        };
        let size = (work.stage.width, work.stage.height);
        let gpu = self.renderer.gpu.clone();
        if self
            .screen
            .as_ref()
            .is_none_or(|screen| screen.layer != layer)
        {
            // SAFETY: the shell keeps the layer alive until it drops this view, which joins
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
        if screen.size != size {
            configure(&screen.surface, &gpu, size)?;
            screen.size = size;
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
                return Err("the scene's layer was refused".to_owned());
            }
        };
        self.ready(laid, &work.stage, work.moment);
        let commands = self.commands(
            reel,
            laid,
            &texture.texture.create_view(&Default::default()),
        );
        {
            let _drawing = crate::drawing();
            gpu.queue.submit([commands]);
        }
        gpu.queue.present(texture);
        Ok(true)
    }
}

/// The layer takes frames in the window's own colour space, as the pictures come
/// (`kit::display`).
#[cfg(target_os = "macos")]
fn configure(
    surface: &wgpu::Surface<'_>,
    gpu: &northroom_media::gpu::Gpu,
    size: (u32, u32),
) -> Result<(), String> {
    let mut config = surface
        .get_default_config(&gpu.adapter, size.0, size.1)
        .ok_or_else(|| "the scene's layer is not usable on this GPU".to_owned())?;
    config.format = SURFACE;
    config.color_space = wgpu::SurfaceColorSpace::DisplayP3;
    config.desired_maximum_frame_latency = 1;
    config.present_mode = wgpu::PresentMode::Fifo;
    config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
    let _alone = crate::reconfiguring();
    surface.configure(&gpu.device, &config);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_is_drawn_while_it_moves_and_never_while_it_is_still() {
        let clock = Clock::new();
        let mut state = State {
            changed: true,
            ..State::default()
        };
        assert_eq!(due(&state, &clock, clock.last), None, "no window yet");
        (state.stage.width, state.stage.height) = (800, 600);
        assert_eq!(
            due(&state, &clock, clock.last),
            Some(Duration::ZERO),
            "a change"
        );
        state.changed = false;
        assert_eq!(
            due(&state, &clock, clock.last),
            None,
            "still, so nothing is due"
        );
        state.pointer = [1.0, 0.0];
        assert_eq!(due(&state, &clock, clock.last), None, "nor for the pointer");
        state.stage.moves = true;
        let following = due(&state, &clock, clock.last).expect("moving");
        assert!(following <= FOLLOWING_PACE);
        state.pointer = [0.0, 0.0];
        let left = due(&state, &clock, clock.last).expect("moving");
        assert_eq!(left, PACE);
        state.pointer = [1.0, 0.0];
        state.paints = true;
        let left = due(&state, &clock, clock.last).expect("moving");
        assert_eq!(left, PACE, "however the pointer moves");
        state.painted = Some(Frame {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        });
        assert_eq!(due(&state, &clock, clock.last), None, "the last is unseen");
        state.changed = true;
        assert_eq!(due(&state, &clock, clock.last), Some(Duration::ZERO));
    }

    /// Or a check that waits to save a picture of a moving scene would wait for its limit each time.
    #[test]
    fn only_a_change_is_waited_for_and_not_each_frame_of_a_scene_that_moves() {
        let shared = Shared::default();
        {
            let mut state = shared.state.relock();
            (state.stage.width, state.stage.height) = (800, 600);
            state.stage.moves = true;
            state.changed = true;
        }
        let mut clock = Clock::new();
        next_work(&shared, &mut clock).expect("the change");
        assert!(std::mem::take(&mut shared.state.relock().drawing));
        next_work(&shared, &mut clock).expect("the frame after it");
        assert!(!shared.state.relock().drawing);
    }

    #[test]
    fn a_large_window_that_moves_is_painted_from_fewer_pixels_and_looks_the_same() {
        let stage = |width, height| Stage {
            width,
            height,
            scale: 2.0,
            panes: vec![super::super::Pane {
                x: 384.0,
                width: 3456.0,
                height: 2160.0,
                radius: 24.0,
                ..Default::default()
            }],
            ..Stage::default()
        };
        assert_eq!(in_fewer_pixels(&stage(2560, 1600)), None);
        let fewer = in_fewer_pixels(&stage(3840, 2160)).expect("a 4K window");
        let pixels = fewer.width as f32 * fewer.height as f32;
        assert!(pixels <= MOST_MOVING && pixels > MOST_MOVING * 0.99);
        // Everything is where it was, in shares of the window.
        let share = fewer.width as f32 / 3840.0;
        let pane = fewer.panes[0];
        let close = |now: f32, was: f32| (now / was - share).abs() < 0.001;
        assert!(close(pane.x, 384.0) && close(pane.width, 3456.0) && close(pane.radius, 24.0));
        assert!(close(fewer.scale, 2.0) && close(fewer.height as f32, 2160.0));
    }

    /// The picture a skin's own could not be read in place of is not shown under it again.
    #[test]
    fn a_bare_scene_lets_go_of_the_picture_before_it() {
        let Ok(renderer) = Renderer::new() else {
            // A machine without a GPU has no scene.
            return;
        };
        let view = View {
            shared: Arc::default(),
            thread: None,
        };
        view.shared.change(|state| {
            (state.stage.width, state.stage.height) = (8, 8);
            state.ready = true;
        });
        let mut drawing = Drawing::with(renderer);
        let mut clock = Clock::new();
        let mut draw = || {
            let work = next_work(&view.shared, &mut clock).expect("work");
            drawing.show(&view.shared, &mut clock, work).expect("drawn");
            drawing.laid.is_some()
        };
        view.wear(Art {
            picture: super::super::Pixels {
                width: 2,
                height: 2,
                bgra: vec![255; 16],
            },
            ..Art::default()
        });
        assert!(draw() && view.ready());
        view.bare();
        assert!(!view.ready());
        assert!(!draw() && !view.ready() && view.settled());
    }
}
