//! What a page draws on Windows, as it draws it. The browser draws into a visual of the system's
//! compositor, which no window shows, and the system hands over each frame of it on the graphics
//! card (Windows.Graphics.Capture). A page that is still hands over none and costs nothing. One
//! that moves is seen at the pace it moves; a preview (`Engine::snapshot`) is a PNG the browser
//! writes and this process reads, many times slower.

use super::Drawing;
use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CompositionController;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::UI::Composition::{Compositor, ContainerVisual};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11Device4, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::{Interface, Result};
use windows_numerics::Vector2;

/// Frames the system may have on the way: one kept here, one being read and one being drawn.
const BUFFERS: i32 = 3;
/// The least between two frames, in the system's units of 100 nanoseconds: 120 a second, on a
/// screen however quick.
const APART: TimeSpan = TimeSpan { Duration: 80_000 };
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// Kept until the process is gone. A thread's own values are dropped as the process ends, when
/// Windows has stopped its other threads, and a graphics device let go then ends it with a crash.
type Kept<T> = ManuallyDrop<RefCell<Option<T>>>;

thread_local! {
    /// The main thread's compositor, and the queue it needs there for as long as it lives.
    static COMPOSITOR: Kept<(Compositor, Option<DispatcherQueueController>)> =
        const { ManuallyDrop::new(RefCell::new(None)) };
    /// The graphics card, shared by every page; none before the first, and after one was lost.
    static GRAPHICS: Kept<Rc<Graphics>> = const { ManuallyDrop::new(RefCell::new(None)) };
}

fn compositor() -> Result<Compositor> {
    if let Some(made) = COMPOSITOR.with(|slot| slot.borrow().as_ref().map(|(made, _)| made.clone()))
    {
        return Ok(made);
    }
    let queue = match DispatcherQueue::GetForCurrentThread() {
        Ok(_) => None,
        // SAFETY: a queue for this thread, whose messages the main loop hands out.
        Err(_) => Some(unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })
        }?),
    };
    let made = Compositor::new()?;
    COMPOSITOR.with(|slot| slot.replace(Some((made.clone(), queue))));
    Ok(made)
}

/// The graphics card as frames are read from it.
struct Graphics {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// The same card, under the name the system's capture knows it by.
    shared: IDirect3DDevice,
    /// The pages whose frames are on it, to tell when it is gone.
    pages: Arc<Mutex<Vec<Arc<Latest>>>>,
}

impl Graphics {
    /// The card in use, or a new one after it was lost: its driver was updated or began again.
    fn get() -> Result<Rc<Self>> {
        // SAFETY: a plain question of a live device.
        let works = |made: &Rc<Self>| unsafe { made.device.GetDeviceRemovedReason() }.is_ok();
        if let Some(made) = GRAPHICS.with(|slot| slot.borrow().clone().filter(works)) {
            return Ok(made);
        }
        let made = Rc::new(Self::new()?);
        GRAPHICS.with(|slot| slot.replace(Some(made.clone())));
        Ok(made)
    }

    fn new() -> Result<Self> {
        // A computer with no graphics card draws with its processor.
        let (device, context) =
            device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP))?;
        // SAFETY: plain calls on the device made above. Frames are read on threads of their own.
        let shared = unsafe {
            let _ = context
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?
        };
        let pages: Arc<Mutex<Vec<Arc<Latest>>>> = Arc::default();
        tell_when_lost(&device, pages.clone())?;
        Ok(Self {
            device,
            context,
            shared,
            pages,
        })
    }
}

fn device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: the loader call, with live places for what it makes.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    device.zip(context).ok_or_else(windows::core::Error::empty)
}

/// Tells `pages` once `device` is gone: its frames stop without a word. A thread waits for it.
fn tell_when_lost(device: &ID3D11Device, pages: Arc<Mutex<Vec<Arc<Latest>>>>) -> Result<()> {
    // SAFETY: an event of its own, which the thread below closes.
    let gone = unsafe { CreateEventW(None, true, false, None) }?;
    // SAFETY: plain calls on a live device and event.
    unsafe {
        device
            .cast::<ID3D11Device4>()?
            .RegisterDeviceRemovedEvent(gone)
    }?;
    let gone = gone.0 as usize;
    std::thread::spawn(move || {
        let gone = HANDLE(gone as *mut _);
        // SAFETY: the event made above, which no one else closes.
        unsafe {
            WaitForSingleObject(gone, INFINITE);
            let _ = CloseHandle(gone);
        }
        for page in lock(&pages).drain(..) {
            page.set(What::Lost);
        }
    });
    Ok(())
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What there is of a page to take.
#[derive(Default)]
enum What {
    #[default]
    Nothing,
    Frame(Direct3D11CaptureFrame),
    /// The graphics card is gone, and its frames with it.
    Lost,
}

/// The page's last frame until it is taken, and who waits for one.
#[derive(Default)]
struct Latest {
    held: Mutex<(What, Option<Waker>)>,
}

impl Latest {
    /// Keeps `what` over what was there, whose place the system may draw in again.
    fn set(&self, what: What) {
        let (replaced, waits) = {
            let mut held = lock(&self.held);
            (std::mem::replace(&mut held.0, what), held.1.take())
        };
        drop(replaced);
        if let Some(waits) = waits {
            waits.wake();
        }
    }

    /// The next frame not taken yet. None once the graphics card is gone.
    async fn take(&self) -> Option<Direct3D11CaptureFrame> {
        poll_fn(|cx| {
            let mut held = lock(&self.held);
            match std::mem::take(&mut held.0) {
                What::Frame(frame) => Poll::Ready(Some(frame)),
                What::Lost => Poll::Ready(None),
                What::Nothing => {
                    held.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// The system handing over what a visual shows, until it is dropped.
struct Capture {
    graphics: Rc<Graphics>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    latest: Arc<Latest>,
}

impl Capture {
    fn begin(item: &GraphicsCaptureItem, size: (u32, u32)) -> Result<Self> {
        let graphics = Graphics::get()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &graphics.shared,
            FORMAT,
            BUFFERS,
            sized(size),
        )?;
        let latest = Arc::new(Latest::default());
        let keeps = latest.clone();
        pool.FrameArrived(&TypedEventHandler::new(
            move |pool: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                if let Some(pool) = pool.as_ref()
                    && let Ok(frame) = pool.TryGetNextFrame()
                {
                    keeps.set(What::Frame(frame));
                }
                Ok(())
            },
        ))?;
        let session = pool.CreateCaptureSession(item)?;
        // Not on every Windows, and only these: no pointer in the picture and no border round it.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetMinUpdateInterval(APART);
        session.StartCapture()?;
        lock(&graphics.pages).push(latest.clone());
        Ok(Self {
            graphics,
            pool,
            session,
            latest,
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        lock(&self.graphics.pages).retain(|page| !Arc::ptr_eq(page, &self.latest));
    }
}

fn sized((width, height): (u32, u32)) -> SizeInt32 {
    SizeInt32 {
        Width: width as i32,
        Height: height as i32,
    }
}

/// What a page draws, frame by frame.
pub struct Frames {
    visual: ContainerVisual,
    item: GraphicsCaptureItem,
    size: Cell<(u32, u32)>,
    /// None after the graphics card was lost and no other was there yet.
    capture: RefCell<Option<Capture>>,
}

impl Frames {
    /// Has `controller`'s page drawn where its frames are handed over, at `size`.
    pub fn of(controller: &ICoreWebView2CompositionController, size: (u32, u32)) -> Result<Self> {
        let visual = compositor()?.CreateContainerVisual()?;
        visual.SetSize(vector(size))?;
        // SAFETY: a plain WebView2 call on the main thread with a live visual.
        unsafe { controller.SetRootVisualTarget(&visual) }?;
        let item = GraphicsCaptureItem::CreateFromVisual(&visual)?;
        let capture = Capture::begin(&item, size)?;
        Ok(Self {
            visual,
            item,
            size: Cell::new(size),
            capture: RefCell::new(Some(capture)),
        })
    }

    /// The page is `size` now.
    pub fn resize(&self, size: (u32, u32)) {
        if self.size.replace(size) == size {
            return;
        }
        let resized = self.visual.SetSize(vector(size)).and_then(|()| {
            self.capture.borrow().as_ref().map_or(Ok(()), |capture| {
                let shared = &capture.graphics.shared;
                capture.pool.Recreate(shared, FORMAT, BUFFERS, sized(size))
            })
        });
        if let Err(error) = resized {
            eprintln!(
                "html\tthe page's frames keep their size: {}",
                error.message()
            );
        }
    }

    /// The page's next frame: what it shows, once that changed since the last one taken. None
    /// while no graphics card hands frames over; the next call tries again.
    pub async fn next(&self) -> Option<Drawing> {
        loop {
            if self.capture.borrow().is_none() {
                match Capture::begin(&self.item, self.size.get()) {
                    Ok(capture) => *self.capture.borrow_mut() = Some(capture),
                    Err(error) => {
                        eprintln!("html\tno frames of the page: {}", error.message());
                        return None;
                    }
                }
            }
            let latest = self.capture.borrow().as_ref()?.latest.clone();
            let frame = latest.take().await;
            let capture = self.capture.borrow();
            let graphics = &capture.as_ref()?.graphics;
            if let Some(frame) = frame {
                return Some(Drawing::Frame(Frame {
                    frame,
                    device: graphics.device.clone(),
                    context: graphics.context.clone(),
                }));
            }
            drop(capture);
            self.capture.borrow_mut().take();
        }
    }
}

fn vector((width, height): (u32, u32)) -> Vector2 {
    Vector2 {
        X: width as f32,
        Y: height as f32,
    }
}

/// A frame on the graphics card.
pub struct Frame {
    frame: Direct3D11CaptureFrame,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

impl Frame {
    /// Reads it, in the host's format.
    pub fn picture(&self) -> Result<crate::picture::Picture> {
        let size = self.frame.ContentSize()?;
        let mut shape = D3D11_TEXTURE2D_DESC::default();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: plain calls on a live frame and device; the copy is mapped until it is read.
        unsafe {
            let drawn: ID3D11Texture2D = self
                .frame
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?;
            drawn.GetDesc(&mut shape);
            let width = shape.Width.min(size.Width.max(1) as u32);
            let height = shape.Height.min(size.Height.max(1) as u32);
            shape.Usage = D3D11_USAGE_STAGING;
            shape.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            (shape.BindFlags, shape.MiscFlags) = (0, 0);
            let mut copy = None;
            self.device.CreateTexture2D(&shape, None, Some(&mut copy))?;
            let copy = copy.ok_or_else(windows::core::Error::empty)?;
            self.context.CopyResource(&copy, &drawn);
            self.context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let row = width as usize * 4;
            let mut rgba = Vec::with_capacity(row * height as usize);
            for y in 0..height as usize {
                let from = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                rgba.extend_from_slice(std::slice::from_raw_parts(from, row));
            }
            self.context.Unmap(&copy, 0);
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            Ok(crate::picture::Picture {
                width,
                height,
                rgba,
            })
        }
    }
}
