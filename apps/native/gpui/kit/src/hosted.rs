//! Native views under the GPUI view, shown through holes GPUI leaves in its frame (ADR-0001).
//! The core's video preview presents to a `CAMetalLayer` from its own thread, and a live HTML
//! page is a web view; GPUI can draw neither. The window background is painted around this
//! frame's holes (`ground`), so GPUI's frame is clear there and Core Animation shows the view
//! below. Anything a screen draws over a hole, such as player controls, sits over the view.
//!
//! Holes are cut during prepaint (`cut`), before anything paints. A hole may also supply what its
//! view shows, for window captures (`fill_holes`), since a capture of GPUI's frame doesn't
//! contain other views' pixels.

use gpui::{Bounds, Hsla, IntoElement, Pixels, Styled, Window, canvas};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// How a view stands in its frame while it is moved by hand: turned about its middle, in radians
/// clockwise, larger or smaller than the frame, and a little below it, in points. What it holds is
/// not laid out again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stance {
    pub tilt: f64,
    pub scale: f64,
    pub drop: f64,
}

impl Stance {
    pub const REST: Self = Self {
        tilt: 0.0,
        scale: 1.0,
        drop: 0.0,
    };
}

/// What a hosted view shows, as row-major RGB pixels.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    /// How opaque each pixel is, with `rgb` multiplied by it, for a view that leaves some clear.
    pub alpha: Option<Vec<u8>>,
}

/// What a hosted view currently shows, for window captures; `None` if unknown.
pub type Shows = Rc<dyn Fn() -> Option<Picture>>;

struct Hole {
    bounds: Bounds<Pixels>,
    shows: Option<Shows>,
    /// The view under it is interactive and GPUI forwards its input (`hosted_input`).
    used: bool,
}

thread_local! {
    static HOLES: RefCell<Vec<Hole>> = const { RefCell::new(Vec::new()) };
}

/// Leaves `bounds` (window points) clear this frame over a native view showing `shows`. Call
/// during prepaint.
pub fn cut(bounds: Bounds<Pixels>, shows: Option<Shows>) {
    HOLES.with(|holes| {
        holes.borrow_mut().push(Hole {
            bounds,
            shows,
            used: false,
        })
    });
}

/// `cut` over an interactive view (a live page, a PDF) whose input GPUI forwards.
pub fn cut_used(bounds: Bounds<Pixels>, shows: Option<Shows>) {
    HOLES.with(|holes| {
        holes.borrow_mut().push(Hole {
            bounds,
            shows,
            used: true,
        })
    });
}

/// Whether `point` (window points) is in a hole cut this frame over an interactive view.
pub fn over_used(point: gpui::Point<Pixels>) -> bool {
    HOLES.with(|holes| {
        holes
            .borrow()
            .iter()
            .any(|hole| hole.used && hole.bounds.contains(&point))
    })
}

/// `area` minus every hole cut this frame, as rectangles.
pub(crate) fn around(area: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    HOLES.with(|holes| {
        holes.borrow().iter().fold(vec![area], |parts, hole| {
            parts
                .into_iter()
                .flat_map(|part| without(part, hole.bounds))
                .collect()
        })
    })
}

/// `part` minus `hole`, as up to four bands.
fn without(part: Bounds<Pixels>, hole: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    let cut = part.intersect(&hole);
    if cut.size.width <= gpui::px(0.0) || cut.size.height <= gpui::px(0.0) {
        return vec![part];
    }
    let (left, top) = (part.origin.x, part.origin.y);
    let (right, bottom) = (left + part.size.width, top + part.size.height);
    let (cut_left, cut_top) = (cut.origin.x, cut.origin.y);
    let (cut_right, cut_bottom) = (cut_left + cut.size.width, cut_top + cut.size.height);
    let band = |x0: Pixels, y0: Pixels, x1: Pixels, y1: Pixels| {
        Bounds::from_corners(gpui::point(x0, y0), gpui::point(x1, y1))
    };
    [
        band(left, top, right, cut_top),
        band(left, cut_bottom, right, bottom),
        band(left, cut_top, cut_left, cut_bottom),
        band(cut_right, cut_top, right, cut_bottom),
    ]
    .into_iter()
    .filter(|band| band.size.width > gpui::px(0.0) && band.size.height > gpui::px(0.0))
    .collect()
}

/// Fills `area` with `color` except where a hole was cut this frame.
pub fn paint_around(window: &mut Window, area: Bounds<Pixels>, color: Hsla) {
    for part in around(area) {
        crate::draw::fill(window, part, color);
    }
}

/// The window background in `token`, drawn first, over the skin's picture when it has one
/// (`backdrop`), or the skin's scene where the shell paints that (`crate::scene`). During prepaint
/// it clears last frame's holes. It keeps the window's backing the same colour, opaque
/// (`mac::colour_backing`), and paints everywhere outside the holes.
pub fn ground(token: crate::theme::Token) -> impl IntoElement {
    canvas(
        move |_, window, _| {
            HOLES.with(|holes| holes.borrow_mut().clear());
            crate::scene::begin(window);
            #[cfg(target_os = "macos")]
            {
                let backing = gpui::Rgba {
                    a: 1.0,
                    ..crate::theme::stated(token)
                };
                mac::colour_backing(window, backing);
            }
        },
        move |bounds, _, window, _| {
            let picture = crate::backdrop::picture(window, bounds);
            if crate::scene::live() {
                crate::scene::paint(window, bounds);
                return;
            }
            if let Some(picture) = picture {
                paint_picture(window, bounds, &picture);
            }
            paint_around(window, bounds, crate::theme::color(token));
        },
    )
    .absolute()
    .size_full()
}

/// `picture` covering `area`, except where a hole was cut this frame.
fn paint_picture(window: &mut Window, area: Bounds<Pixels>, picture: &Arc<gpui::RenderImage>) {
    let Some(covered) = crate::draw::covering(picture, area) else {
        return;
    };
    for part in around(area) {
        let _ = window.paint_image(part, covered, Default::default(), picture.clone(), 0, false);
    }
}

/// Whether every hole with a `Shows` can supply its picture now. A view drawn on its own thread,
/// like the core's preview, may not have a frame at its current size yet.
pub fn holes_shown() -> bool {
    let shown = HOLES.with(|holes| {
        holes
            .borrow()
            .iter()
            .filter_map(|hole| hole.shows.as_ref())
            .all(|shows| shows().is_some())
    });
    shown && crate::scene::settled()
}

/// Composites what the hosted views show into a capture of GPUI's frame (`image`, at `scale`
/// pixels per point), under what GPUI drew over them. GPUI's colour is premultiplied and clear
/// over a hole, so each view shows through in proportion to GPUI's transparency.
pub fn fill_holes(image: &mut image::RgbaImage, scale: f32) {
    HOLES.with(|holes| {
        for hole in holes.borrow().iter() {
            let Some(picture) = hole.shows.as_ref().and_then(|shows| shows()) else {
                continue;
            };
            lay_under(image, scale, hole.bounds, &picture);
        }
    });
}

/// Lays what is lowest under a capture, once every other view is in it: the skin's scene, or
/// the window's backing (`mac::back`), which shows round a page that is turned.
pub fn lay_scene_under(image: &mut image::RgbaImage, scale: f32) {
    let scene = crate::scene::capture();
    let in_window = scene.is_some();
    let picture = scene.unwrap_or_else(|| {
        let ground = crate::theme::stated(crate::theme::Token::Ground);
        let byte = |value: f32| (value * 255.0).round() as u8;
        Picture {
            width: 1,
            height: 1,
            rgb: [ground.r, ground.g, ground.b].map(byte).to_vec(),
            alpha: None,
        }
    });
    let points = |pixels: u32| gpui::px(pixels as f32 / scale);
    let whole = Bounds {
        origin: Default::default(),
        size: gpui::size(points(image.width()), points(image.height())),
    };
    lay(image, scale, whole, &picture, in_window);
}

/// Draws `picture` (sRGB) into `at` (window points) of a GPUI frame capture at `scale` pixels per
/// point, under what GPUI drew there. Compositing happens in the window's colour space
/// (`crate::display`), so a player's shade drawn over the view darkens it.
pub fn lay_under(image: &mut image::RgbaImage, scale: f32, at: Bounds<Pixels>, picture: &Picture) {
    lay(image, scale, at, picture, false);
}

/// `lay_under`, of a picture already in the window's colour space when `in_window`.
fn lay(
    image: &mut image::RgbaImage,
    scale: f32,
    at: Bounds<Pixels>,
    picture: &Picture,
    in_window: bool,
) {
    let pixel = |value: Pixels| (f32::from(value) * scale).round() as i64;
    let (x0, y0) = (pixel(at.origin.x), pixel(at.origin.y));
    let (width, height) = (pixel(at.size.width), pixel(at.size.height));
    if width <= 0 || height <= 0 || picture.width == 0 || picture.height == 0 {
        return;
    }
    let mut shown = picture.rgb.clone();
    if !in_window {
        crate::display::convert(&mut shown, picture.width, picture.height, 3, [0, 1, 2]);
    }
    let (image_width, image_height) = (i64::from(image.width()), i64::from(image.height()));
    for y in y0.max(0)..(y0 + height).min(image_height) {
        // Nearest-neighbour sample at each hole pixel's centre.
        let from_y = (((y - y0) as f64 + 0.5) * f64::from(picture.height) / height as f64) as u32;
        let from_y = from_y.min(picture.height - 1);
        for x in x0.max(0)..(x0 + width).min(image_width) {
            let over = image.get_pixel_mut(x as u32, y as u32);
            let clear = 1.0 - f32::from(over.0[3]) / 255.0;
            if clear <= 0.0 {
                continue;
            }
            let from_x = (((x - x0) as f64 + 0.5) * f64::from(picture.width) / width as f64) as u32;
            let from_x = from_x.min(picture.width - 1);
            let from = (from_y * picture.width + from_x) as usize;
            let alpha = picture.alpha.as_ref().map_or(255, |alpha| alpha[from]);
            mix_under(over, &shown[from * 3..][..3], alpha, clear);
        }
    }
}

/// Composites RGB `under`, already multiplied by its `alpha`, beneath GPUI's premultiplied
/// `over`, weighted by GPUI's transparency (`clear`).
#[inline]
fn mix_under(over: &mut image::Rgba<u8>, under: &[u8], alpha: u8, clear: f32) {
    for (stored, &laid) in over.0.iter_mut().zip(under.iter().chain([&alpha])) {
        let mixed = f32::from(*stored) + f32::from(laid) * clear;
        *stored = mixed.round().min(255.0) as u8;
    }
}

#[cfg(target_os = "macos")]
/// Makes GPUI's frame clear where nothing is drawn, so holes show what is under them. GPUI clears
/// an opaque window to black and a transparent one to nothing. Beneath every view the window gets
/// a backing in the background colour (`mac::back`). GPUI's frame reaches the screen a frame or
/// two after AppKit moves a hosted view, so while a view moves, part of the previous hole is
/// uncovered and shows the backing instead of the desktop. Runs once per window.
fn clear_window(window: &mut Window) {
    if mac::back(window) {
        window.set_background_appearance(gpui::WindowBackgroundAppearance::Transparent);
    }
}

#[cfg(not(target_os = "macos"))]
pub use elsewhere::HostedView;
#[cfg(target_os = "macos")]
pub use mac::HostedView;
#[cfg(target_os = "macos")]
pub(crate) use mac::let_go_unplaced;

#[cfg(not(target_os = "macos"))]
mod elsewhere {
    //! No native views are hosted on this platform: a film, a page and a skin's scene are read
    //! back and painted by the shell. Holes are still cut, over the window background.

    use gpui::{Bounds, Pixels, Window};
    use std::ffi::c_void;

    pub struct HostedView;

    impl HostedView {
        pub fn metal(_: &mut Window, _: [f64; 3]) -> Self {
            Self
        }

        pub fn metal_lowest(_: &mut Window, _: [f64; 3]) -> Self {
            Self
        }

        pub fn plain(_: &mut Window, _: [f64; 3]) -> Self {
            Self
        }

        pub fn hold(&self, _: *mut c_void, _: Option<*mut c_void>) {}

        pub fn let_go(_: *mut c_void) {}

        /// Null: there is no layer to present to.
        pub fn layer(&self) -> *mut c_void {
            std::ptr::null_mut()
        }

        pub fn place(&mut self, _: Bounds<Pixels>, _: &Window) {}

        pub fn stand(&mut self, _: Bounds<Pixels>, _: super::Stance, _: &Window) {}

        pub fn stand_cut(&mut self, _: Bounds<Pixels>, _: Bounds<Pixels>, _: &Window) {}

        pub fn raise(&self) {}
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Stance, clear_window};
    use gpui::{Bounds, Pixels, Window};
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::rc::Rc;

    type Id = *mut AnyObject;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    // SAFETY: matches Core Graphics' `CGRect`, a `CGPoint` then a `CGSize`, each two doubles.
    unsafe impl objc2::encode::Encode for Rect {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
            "CGRect",
            &[
                objc2::encode::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
                objc2::encode::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]),
            ],
        );
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct At {
        x: f64,
        y: f64,
    }

    // SAFETY: matches Core Graphics' `CGPoint`, two doubles.
    unsafe impl objc2::encode::Encode for At {
        const ENCODING: objc2::encode::Encoding =
            objc2::encode::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    /// Core Graphics' `CGAffineTransform`: a 2 by 2 matrix by rows, then a move.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Affine([f64; 6]);

    // SAFETY: matches Core Graphics' `CGAffineTransform`, six doubles.
    unsafe impl objc2::encode::Encode for Affine {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
            "CGAffineTransform",
            &[
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
            ],
        );
    }

    /// The transform that gives a layer `stance` about its middle, which is `from_anchor` from
    /// the point the layer turns about. AppKit's y goes up, so clockwise is a negative turn and
    /// down a negative move.
    fn turned(stance: Stance, from_anchor: (f64, f64)) -> Affine {
        let (sin, cos) = (-stance.tilt).sin_cos();
        let (sin, cos) = (sin * stance.scale, cos * stance.scale);
        let (x, y) = from_anchor;
        Affine([
            cos,
            sin,
            -sin,
            cos,
            x - (x * cos - y * sin),
            y - (x * sin + y * cos) - stance.drop,
        ])
    }

    type CFTypeRef = *const c_void;

    /// Opaque Core Graphics colour, used only behind a pointer.
    #[repr(C)]
    struct CGColor {
        _opaque: [u8; 0],
    }

    // SAFETY: a `CGColorRef` is a pointer to the opaque `struct CGColor`, which is how
    // `-[CALayer setBackgroundColor:]` takes it; a debug build's `objc2` checks that it is sent so.
    unsafe impl objc2::encode::RefEncode for CGColor {
        const ENCODING_REF: objc2::encode::Encoding =
            objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("CGColor", &[]));
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorCreateSRGB(red: f64, green: f64, blue: f64, alpha: f64) -> CFTypeRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(value: CFTypeRef);
    }

    #[link(name = "QuartzCore", kind = "framework")]
    unsafe extern "C" {}

    /// Fills `layer` with `rgb` (sRGB), opaque.
    ///
    /// # Safety
    /// `layer` must be a live `CALayer`.
    unsafe fn fill(layer: Id, rgb: [f64; 3]) {
        // SAFETY: a live layer, which retains the colour; the colour is released after.
        unsafe {
            let colour = CGColorCreateSRGB(rgb[0], rgb[1], rgb[2], 1.0);
            let _: () = msg_send![layer, setBackgroundColor: colour.cast::<CGColor>()];
            CFRelease(colour);
        }
    }

    /// GPUI's view in `window`, whose superview is the content view.
    fn gpui_view(window: &Window) -> Id {
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::AppKit(handle)) => handle.ns_view.as_ptr().cast(),
            _ => panic!("a GPUI window on a Mac has an AppKit view"),
        }
    }

    /// A window's backing: a view beneath all others, filling the content view. It is retained
    /// here as well as by its window, so it stays alive while listed.
    struct Backing {
        view: Id,
        /// The last colour set, in sRGB.
        colour: Option<gpui::Rgba>,
    }

    thread_local! {
        static BACKINGS: RefCell<Vec<Backing>> = const { RefCell::new(Vec::new()) };
    }

    /// The index in `backings` of `ns_window`'s backing, after dropping backings whose windows
    /// have closed.
    fn backing_of(backings: &mut Vec<Backing>, ns_window: Id) -> Option<usize> {
        // SAFETY: each backing's view is retained here, so it is alive; AppKit calls on the main
        // thread.
        unsafe {
            backings.retain(|backing| {
                let window: Id = msg_send![backing.view, window];
                if window.is_null() {
                    let _: () = msg_send![backing.view, removeFromSuperview];
                    let _: () = msg_send![backing.view, release];
                }
                !window.is_null()
            });
            backings.iter().position(|backing| {
                let window: Id = msg_send![backing.view, window];
                window == ns_window
            })
        }
    }

    /// The `NSWindow` for `window`.
    fn ns_window_of(window: &Window) -> Id {
        // SAFETY: a live view, on the main thread.
        unsafe { msg_send![gpui_view(window), window] }
    }

    /// Adds a backing beneath every view of `window` if it has none. Returns whether one was
    /// added.
    pub(super) fn back(window: &Window) -> bool {
        let gpui = gpui_view(window);
        let ns_window = ns_window_of(window);
        let backed = BACKINGS.with(|backings| backing_of(&mut backings.borrow_mut(), ns_window));
        if backed.is_some() {
            return false;
        }
        // SAFETY: AppKit calls on the main thread; the view is retained here (`Backing`) and by
        // the content view.
        let view = unsafe {
            let content: Id = msg_send![gpui, superview];
            if content.is_null() {
                return false;
            }
            let bounds: Rect = msg_send![content, bounds];
            let view: Id = msg_send![class!(NSView), alloc];
            let view: Id = msg_send![view, initWithFrame: bounds];
            let _: () = msg_send![view, setWantsLayer: Bool::YES];
            // NSViewWidthSizable | NSViewHeightSizable: resizes with the window.
            let _: () = msg_send![view, setAutoresizingMask: 18_usize];
            // NSWindowBelow relative to nil: beneath every other view.
            let _: () = msg_send![content, addSubview: view, positioned: -1_isize, relativeTo: std::ptr::null_mut::<AnyObject>()];
            view
        };
        BACKINGS.with(|backings| backings.borrow_mut().push(Backing { view, colour: None }));
        true
    }

    /// Sets `window`'s backing to `colour` (sRGB) if it has a backing of a different colour.
    pub(super) fn colour_backing(window: &Window, colour: gpui::Rgba) {
        let ns_window = ns_window_of(window);
        BACKINGS.with(|backings| {
            let mut backings = backings.borrow_mut();
            let Some(index) = backing_of(&mut backings, ns_window) else {
                return;
            };
            let backing = &mut backings[index];
            if backing.colour == Some(colour) {
                return;
            }
            backing.colour = Some(colour);
            let view = backing.view;
            let rgb = [colour.r, colour.g, colour.b].map(f64::from);
            at_once(|| {
                // SAFETY: a view retained here, which has a layer, on the main thread.
                unsafe {
                    let layer: Id = msg_send![view, layer];
                    fill(layer, rgb);
                }
            });
        });
    }

    /// Runs `change` with Core Animation's implicit animations disabled.
    fn at_once(change: impl FnOnce()) {
        // SAFETY: Core Animation calls on the main thread.
        unsafe {
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions: Bool::YES];
            change();
            let _: () = msg_send![class!(CATransaction), commit];
        }
    }

    /// How many frames a view with no place in them stays under the window. GPUI presents
    /// separately from AppKit's views and lands a few frames later, so the last frame with the
    /// view's hole is still on screen. Removing the view at once would let the hole show through;
    /// left longer over a skin's scene, where GPUI's frame is clear, it shows through what was
    /// drawn after it. Filmed at 120 frames a second, 4 leaves neither: 3 is a frame too few.
    const FRAMES_LEFT_OUT: u8 = 4;

    /// Where a hosted view is. The list of all has it until the view is let go.
    struct Place {
        view: Id,
        /// Frame in AppKit coordinates and layer scale; `None` while hidden. A change in window
        /// height can move a fixed-height widget even when its top-left coordinates stay the same.
        shown: Cell<Option<(Rect, f64)>>,
        /// How many frames have ended since it was placed, counting the one it was placed in.
        ended: Cell<u8>,
        /// Whether its `HostedView` is gone.
        dropped: Cell<bool>,
    }

    /// What becomes of a view as a frame ends.
    #[derive(Debug, PartialEq)]
    enum Next {
        Stays,
        /// It had no place in the frame, but its hole may still be on screen.
        Waits,
        Goes,
    }

    thread_local! {
        static PLACES: RefCell<Vec<Rc<Place>>> = const { RefCell::new(Vec::new()) };
    }

    impl Place {
        /// The place of `view`, which is retained until it is let go.
        fn of(view: Id) -> Rc<Self> {
            let place = Rc::new(Self {
                view,
                shown: Cell::new(None),
                ended: Cell::new(0),
                dropped: Cell::new(false),
            });
            PLACES.with_borrow_mut(|places| places.push(place.clone()));
            place
        }

        fn hide(&self) {
            if self.shown.take().is_some() {
                at_once(|| {
                    // SAFETY: the view is live on the main thread.
                    let _: () = unsafe { msg_send![self.view, setHidden: Bool::YES] };
                });
            }
        }

        fn end_frame(&self) -> Next {
            let left_out = self.ended.get();
            self.ended.set(left_out.saturating_add(1));
            let hidden = self.shown.get().is_none() && !self.dropped.get();
            if left_out == 0 || hidden {
                Next::Stays
            } else if left_out < FRAMES_LEFT_OUT {
                Next::Waits
            } else {
                Next::Goes
            }
        }
    }

    /// Ends a frame, once every view is drawn: hides each hosted view left out of the last
    /// `FRAMES_LEFT_OUT`, removes it if it was dropped, and requests frames for those that wait.
    /// It goes by the frames and not by the drop, which comes late: GPUI's last frame holds a
    /// screen until the next is drawn, and nothing asks for another after that.
    pub(crate) fn let_go_unplaced(window: &Window) {
        PLACES.with_borrow_mut(|places| {
            places.retain(|place| match place.end_frame() {
                Next::Stays => true,
                Next::Waits => {
                    window.request_animation_frame();
                    true
                }
                Next::Goes => {
                    place.hide();
                    let dropped = place.dropped.get();
                    if dropped {
                        // SAFETY: releases the view retained in `metal` or `plain`, on the main
                        // thread.
                        unsafe {
                            let _: () = msg_send![place.view, removeFromSuperview];
                            let _: () = msg_send![place.view, release];
                        }
                    }
                    !dropped
                }
            });
        });
    }

    /// A native view under the GPUI view, placed where a hole is cut.
    pub struct HostedView {
        view: Id,
        /// GPUI's view, which takes the keys back when this view goes away holding them.
        above: Id,
        layer: Id,
        place: Rc<Place>,
        /// How it stands in that frame (`stand`).
        stance: Stance,
        /// Where what it holds is in it while it shows a part of that only (`stand_cut`).
        cut: Option<Rect>,
        /// How it was last shaped (`shape`).
        shaped: Option<(f64, bool, [f64; 3])>,
        /// Unique number, used to name the accessibility element that stands in for the view.
        number: u64,
    }

    static NUMBERED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn numbered() -> u64 {
        NUMBERED.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    impl HostedView {
        /// A view hosting a `CAMetalLayer` for the core to present to, showing `rgb` (sRGB)
        /// until the first frame.
        pub fn metal(window: &mut Window, rgb: [f64; 3]) -> Self {
            clear_window(window);
            let above = gpui_view(window);
            // SAFETY: AppKit and Core Animation calls on the main thread; the view and layer are
            // retained here and released in `let_go_unplaced`.
            unsafe {
                let layer: Id = msg_send![class!(CAMetalLayer), new];
                let _: () = msg_send![layer, setOpaque: Bool::YES];
                fill(layer, rgb);
                let scale = crate::zoom::backing_scale(window);
                let _: () = msg_send![layer, setContentsScale: scale];
                let view: Id = msg_send![class!(NSView), alloc];
                let view: Id = msg_send![view, initWithFrame: Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }];
                // Layer-hosting: set the layer before `wantsLayer`.
                let _: () = msg_send![view, setLayer: layer];
                let _: () = msg_send![view, setWantsLayer: Bool::YES];
                // The view now owns the layer.
                let _: () = msg_send![layer, release];
                Self::put_below(view, above);
                Self {
                    view,
                    above,
                    layer,
                    place: Place::of(view),
                    stance: Stance::REST,
                    cut: None,
                    shaped: None,
                    number: numbered(),
                }
            }
        }

        /// `metal`, below every other hosted view, whenever it is made: the skin's scene.
        pub fn metal_lowest(window: &mut Window, rgb: [f64; 3]) -> Self {
            let lowest = Self::metal(window, rgb);
            let ns_window = ns_window_of(window);
            BACKINGS.with(|backings| {
                let mut backings = backings.borrow_mut();
                let Some(index) = backing_of(&mut backings, ns_window) else {
                    return;
                };
                let backing = backings[index].view;
                // SAFETY: live views of one content view, on the main thread; adding a subview
                // again moves it. NSWindowAbove: just over the backing.
                unsafe {
                    let content: Id = msg_send![backing, superview];
                    let _: () = msg_send![content, addSubview: lowest.view, positioned: 1_isize, relativeTo: backing];
                }
            });
            lowest
        }

        /// A plain view filled with `rgb` (sRGB) that holds other native views (`hold`), such as
        /// a live page's web view.
        pub fn plain(window: &mut Window, rgb: [f64; 3]) -> Self {
            clear_window(window);
            let above = gpui_view(window);
            // SAFETY: AppKit and Core Animation calls on the main thread; the view is retained
            // here and released in `let_go_unplaced`.
            unsafe {
                let view: Id = msg_send![class!(NSView), alloc];
                let view: Id = msg_send![view, initWithFrame: Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }];
                let _: () = msg_send![view, setWantsLayer: Bool::YES];
                let layer: Id = msg_send![view, layer];
                fill(layer, rgb);
                Self::put_below(view, above);
                Self {
                    view,
                    above,
                    layer,
                    place: Place::of(view),
                    stance: Stance::REST,
                    cut: None,
                    shaped: None,
                    number: numbered(),
                }
            }
        }

        /// Adds `child` (an `NSView`) to this view, resizing with it, on top or just below
        /// `below`.
        pub fn hold(&self, child: *mut c_void, below: Option<*mut c_void>) {
            let child: Id = child.cast();
            // SAFETY: live views, on the main thread.
            unsafe {
                let bounds: Rect = msg_send![self.view, bounds];
                let _: () = msg_send![child, setFrame: bounds];
                // NSViewWidthSizable | NSViewHeightSizable.
                let _: () = msg_send![child, setAutoresizingMask: 18_usize];
                match below {
                    Some(sibling) => {
                        let sibling: Id = sibling.cast();
                        let _: () = msg_send![self.view, addSubview: child, positioned: -1_isize, relativeTo: sibling];
                    }
                    None => {
                        let _: () = msg_send![self.view, addSubview: child];
                    }
                }
            }
        }

        /// Removes `child` from its superview.
        pub fn let_go(child: *mut c_void) {
            // SAFETY: a live view, on the main thread.
            let _: () = unsafe { msg_send![child.cast::<AnyObject>(), removeFromSuperview] };
        }

        /// # Safety
        /// Both views must be live, and this must run on the main thread.
        unsafe fn put_below(view: Id, above: Id) {
            // SAFETY: upheld by the caller.
            unsafe {
                let content: Id = msg_send![above, superview];
                // NSWindowBelow: beneath GPUI's view.
                let _: () =
                    msg_send![content, addSubview: view, positioned: -1_isize, relativeTo: above];
            }
        }

        /// The identifier of the accessibility element VoiceOver reads in place of this view.
        /// The screen showing the view gives that element this id with `accessibility_id`.
        pub fn read_in_place(&self) -> String {
            let element = crate::platform::hosted_element(self.number);
            crate::platform::show_hosted(&element, self.view.cast());
            element
        }

        /// Rounds the view's corners by `radius`, and has nothing of its own show behind what it
        /// holds when `clear`, else `rgb` (sRGB): a pinned page over the skin's glass.
        pub fn shape(&mut self, radius: f64, clear: bool, rgb: [f64; 3]) {
            let radius = radius * f64::from(crate::zoom::now());
            if self.shaped == Some((radius, clear, rgb)) {
                return;
            }
            self.shaped = Some((radius, clear, rgb));
            let layer = self.layer;
            at_once(|| {
                // SAFETY: the layer is live, on the main thread.
                unsafe {
                    let _: () = msg_send![layer, setCornerRadius: radius];
                    let _: () = msg_send![layer, setMasksToBounds: Bool::new(radius > 0.0)];
                    if clear {
                        let _: () =
                            msg_send![layer, setBackgroundColor: std::ptr::null::<CGColor>()];
                    } else {
                        fill(layer, rgb);
                    }
                }
            });
        }

        /// The view's layer (a `CAMetalLayer` for `metal`).
        pub fn layer(&self) -> *mut c_void {
            self.layer.cast()
        }

        /// Keep the view alive but out of the way of any other hosted view, e.g. a
        /// full-screen movie. The next placement shows it again.
        pub fn hide(&mut self) {
            self.place.hide();
        }

        /// Puts the view over every other hosted view, still under GPUI's.
        pub fn raise(&self) {
            // SAFETY: live views of one content view, on the main thread; adding a subview again
            // moves it.
            unsafe { Self::put_below(self.view, self.above) };
        }

        /// Moves the view to `frame` (window points from the top left) without animating.
        pub fn place(&mut self, frame: Bounds<Pixels>, window: &Window) {
            self.stand(frame, Stance::REST, window);
        }

        /// `place`, showing only what is in `within` of it. What it holds keeps its size, so a
        /// page is not laid out again as it goes out of sight.
        pub fn stand_cut(
            &mut self,
            frame: Bounds<Pixels>,
            within: Bounds<Pixels>,
            window: &Window,
        ) {
            let shows = frame.intersect(&within);
            let backing = crate::zoom::backing_scale(window);
            let (whole, seen) = (
                crate::zoom::system(frame, backing),
                crate::zoom::system(shows, backing),
            );
            let held = Rect {
                x: whole.x - seen.x,
                // AppKit's y goes up from the foot.
                y: seen.y + seen.height - whole.y - whole.height,
                width: whole.width,
                height: whole.height,
            };
            self.fit(
                shows,
                (shows != frame).then_some(held),
                Stance::REST,
                window,
            );
        }

        /// `place`, standing in the frame as `stance` says.
        pub fn stand(&mut self, frame: Bounds<Pixels>, stance: Stance, window: &Window) {
            self.fit(frame, None, stance, window);
        }

        /// Moves the view to `frame`, with what it holds at `cut` in it, or filling it with none.
        fn fit(
            &mut self,
            frame: Bounds<Pixels>,
            cut: Option<Rect>,
            stance: Stance,
            window: &Window,
        ) {
            if self.cut == cut {
                return self.move_to(frame, stance, window);
            }
            self.cut = cut;
            let view = self.view;
            at_once(|| {
                // SAFETY: live views, on the main thread.
                unsafe {
                    // Else they are laid out at the size between the two as well.
                    let _: () = msg_send![view, setAutoresizesSubviews: Bool::NO];
                    self.move_to(frame, stance, window);
                    let whole: Rect = msg_send![view, bounds];
                    let held: Id = msg_send![view, subviews];
                    let count: usize = msg_send![held, count];
                    for at in 0..count {
                        let child: Id = msg_send![held, objectAtIndex: at];
                        let _: () = msg_send![child, setFrame: cut.unwrap_or(whole)];
                    }
                    let _: () = msg_send![view, setAutoresizesSubviews: Bool::new(cut.is_none())];
                }
            });
        }

        fn move_to(&mut self, frame: Bounds<Pixels>, stance: Stance, window: &Window) {
            let scale = crate::zoom::backing_scale(window);
            let placed = crate::zoom::system(frame, scale);
            let flipped = Rect {
                x: placed.x,
                y: crate::zoom::system_height(window) - placed.y - placed.height,
                width: placed.width,
                height: placed.height,
            };
            let (view, layer) = (self.view, self.layer);
            self.place.ended.set(0);
            let shown = self.place.shown.replace(Some((flipped, scale)));
            if shown == Some((flipped, scale)) && self.stance == stance {
                return;
            }
            let reveal = shown.is_none();
            let turns = self.stance != Stance::REST || stance != Stance::REST;
            self.stance = stance;
            at_once(|| {
                // SAFETY: the view and layer are live.
                unsafe {
                    // AppKit places a layer by its frame, which means nothing while it is turned.
                    if turns {
                        let _: () =
                            msg_send![layer, setAffineTransform: turned(Stance::REST, (0.0, 0.0))];
                    }
                    let _: () = msg_send![view, setFrame: flipped];
                    if turns {
                        let anchor: At = msg_send![layer, anchorPoint];
                        let middle = (
                            flipped.width * (0.5 - anchor.x),
                            flipped.height * (0.5 - anchor.y),
                        );
                        let drop = stance.drop * f64::from(crate::zoom::now());
                        let stance = Stance { drop, ..stance };
                        let _: () = msg_send![layer, setAffineTransform: turned(stance, middle)];
                    }
                    let _: () = msg_send![layer, setContentsScale: scale];
                    if reveal {
                        let _: () = msg_send![view, setHidden: Bool::NO];
                    }
                }
            });
        }
    }

    impl HostedView {
        /// Makes GPUI's view the window's first responder if this view or one inside it (a live
        /// page's web view) is. A screen closed by a key or a notification, with no press on
        /// GPUI's view, would otherwise leave AppKit sending every key to a view no longer shown,
        /// so nothing in the window could be typed into until the next press.
        fn give_back_keys(&self) {
            // SAFETY: live views and their window, on the main thread.
            unsafe {
                let window: Id = msg_send![self.view, window];
                if window.is_null() {
                    return;
                }
                let keys: Id = msg_send![window, firstResponder];
                if keys.is_null() {
                    return;
                }
                let is_view: Bool = msg_send![keys, isKindOfClass: class!(NSView)];
                if !is_view.as_bool() {
                    return;
                }
                let inside: Bool = msg_send![keys, isDescendantOf: self.view];
                if inside.as_bool() {
                    let _: Bool = msg_send![window, makeFirstResponder: self.above];
                }
            }
        }
    }

    impl Drop for HostedView {
        /// The view stays under GPUI's view until the frames that showed it are off screen
        /// (`let_go_unplaced`). A theme's scene is dropped as the thread exits, when the lists may
        /// already be destroyed and no frame follows.
        fn drop(&mut self) {
            crate::platform::forget_hosted(&crate::platform::hosted_element(self.number));
            self.give_back_keys();
            self.place.dropped.set(true);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{
            Affine, At, CFTypeRef, CGColor, FRAMES_LEFT_OUT, Id, Next, PLACES, Place, Rect, Stance,
            fill, turned,
        };
        use crate::platform::{forget_hosted, show_hosted};
        use objc2::{class, msg_send};
        use std::cell::RefCell;
        use std::rc::Rc;

        /// A theme's scene lives as long as its thread, so its view can be dropped after the lists
        /// that name it. A panic there aborts the app: quitting with a moving theme crashed.
        #[test]
        fn a_view_dropped_as_its_thread_ends_needs_no_list() {
            struct Kept(Rc<Place>);
            impl Drop for Kept {
                fn drop(&mut self) {
                    assert!(PLACES.try_with(|_| ()).is_err(), "the list is gone first");
                    forget_hosted("a view");
                    self.0.dropped.set(true);
                }
            }
            thread_local!(static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) });
            let ended = std::thread::spawn(|| {
                KEPT.with(|_| ());
                // Used later, so gone sooner.
                show_hosted("a view", std::ptr::null_mut());
                let place = Place::of(std::ptr::null_mut());
                KEPT.set(Some(Kept(place)));
            });
            assert!(ended.join().is_ok());
        }

        /// A view goes by the frames it has no place in, whether or not its screen is dropped yet:
        /// over a skin's scene a page that was left stayed under the words of the file opened
        /// after it, until something else drew the window.
        #[test]
        fn a_view_left_out_of_frames_goes() {
            let place = Place::of(std::ptr::null_mut());
            let shows = || place.shown.set(Some((Rect::default(), 2.0)));
            for _ in 0..2 * FRAMES_LEFT_OUT {
                place.ended.set(0);
                shows();
                assert_eq!(place.end_frame(), Next::Stays, "it was placed");
            }
            for _ in 1..FRAMES_LEFT_OUT {
                assert_eq!(place.end_frame(), Next::Waits, "its hole may be on screen");
            }
            assert_eq!(place.end_frame(), Next::Goes);
            place.shown.set(None);
            assert_eq!(
                place.end_frame(),
                Next::Stays,
                "hidden, it waits to be placed"
            );
            place.dropped.set(true);
            assert_eq!(place.end_frame(), Next::Goes, "nothing places it again");
        }

        /// Where `at` goes.
        fn sent(Affine([a, b, c, d, x, y]): Affine, at: (f64, f64)) -> (f64, f64) {
            (a * at.0 + c * at.1 + x, b * at.0 + d * at.1 + y)
        }

        /// The middle stays where it is however the view is turned or grown, and a quarter turn
        /// clockwise sends the middle of the right side to the bottom, with AppKit's y going up.
        #[test]
        fn a_view_turns_and_grows_about_its_middle() {
            let near = |one: (f64, f64), other: (f64, f64)| {
                (one.0 - other.0).abs() < 1e-9 && (one.1 - other.1).abs() < 1e-9
            };
            let stance = Stance {
                tilt: std::f64::consts::FRAC_PI_2,
                scale: 2.0,
                drop: 0.0,
            };
            let middle = (50.0, 30.0);
            let to = turned(stance, middle);
            assert!(near(sent(to, middle), middle));
            assert!(near(sent(to, (60.0, 30.0)), (50.0, 10.0)));
            let lower = turned(
                Stance {
                    drop: 3.0,
                    ..stance
                },
                middle,
            );
            assert!(near(sent(lower, middle), (50.0, 27.0)));
            let rest = turned(Stance::REST, middle);
            assert_eq!(rest, Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        }

        /// The same of a layer, wherever the point is that it turns about: AppKit puts a view's
        /// at its corner, Core Animation at its middle.
        #[test]
        fn a_layer_turns_about_its_middle_whatever_its_anchor() {
            for anchor in [At { x: 0.0, y: 0.0 }, At { x: 0.5, y: 0.5 }] {
                let frame = Rect {
                    x: 200.0,
                    y: 100.0,
                    width: 100.0,
                    height: 60.0,
                };
                let stance = Stance {
                    tilt: std::f64::consts::FRAC_PI_2,
                    scale: 2.0,
                    drop: 0.0,
                };
                // SAFETY: new layers, released here.
                let (middle, side) = unsafe {
                    let under: Id = msg_send![class!(CALayer), new];
                    let layer: Id = msg_send![class!(CALayer), new];
                    let _: () = msg_send![under, addSublayer: layer];
                    let _: () = msg_send![layer, setAnchorPoint: anchor];
                    let _: () = msg_send![layer, setFrame: frame];
                    let from_anchor = (100.0 * (0.5 - anchor.x), 60.0 * (0.5 - anchor.y));
                    let _: () = msg_send![layer, setAffineTransform: turned(stance, from_anchor)];
                    let sent = |x: f64, y: f64| -> At {
                        msg_send![layer, convertPoint: At { x, y }, toLayer: under]
                    };
                    let ends = (sent(50.0, 30.0), sent(60.0, 30.0));
                    let _: () = msg_send![layer, release];
                    let _: () = msg_send![under, release];
                    ends
                };
                let near = |at: At, x: f64, y: f64| (at.x - x).hypot(at.y - y) < 1e-6;
                assert!(near(middle, 250.0, 130.0), "{middle:?}");
                assert!(near(side, 250.0, 110.0), "{side:?}");
            }
        }

        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGColorGetNumberOfComponents(colour: CFTypeRef) -> usize;
            fn CGColorGetComponents(colour: CFTypeRef) -> *const f64;
        }

        /// A plain view's layer and a film's Metal layer each hold the colour they are filled
        /// with. A layer takes a Core Graphics colour, not an object: a debug build's `objc2`
        /// stops a colour sent as anything else.
        #[test]
        fn a_layer_holds_the_colour_it_is_filled_with() {
            for kind in [class!(CALayer), class!(CAMetalLayer)] {
                // SAFETY: a new layer, released here; its colour is read while it holds it.
                let components = unsafe {
                    let layer: Id = msg_send![kind, new];
                    fill(layer, [0.25, 0.5, 0.75]);
                    let colour: *const CGColor = msg_send![layer, backgroundColor];
                    let count = CGColorGetNumberOfComponents(colour.cast());
                    let components =
                        std::slice::from_raw_parts(CGColorGetComponents(colour.cast()), count)
                            .to_vec();
                    let _: () = msg_send![layer, release];
                    components
                };
                assert_eq!(components, [0.25, 0.5, 0.75, 1.0], "{kind:?}");
            }
        }
    }
}
