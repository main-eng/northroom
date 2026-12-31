//! A film written from pictures by AVFoundation's writer with the system's H.264 encoder
//! (ADR-0004): what a check records of the app's own window (`ev:record`), as the clip of a
//! receipt. Pictures come as RGBA in the window's colour, Display P3, and are tagged so.

use super::av::{
    error_text, four_character_code, kCVImageBufferColorPrimariesKey,
    kCVImageBufferTransferFunctionKey, kCVImageBufferYCbCrMatrixKey, kCVPixelBufferHeightKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey,
    CFTypeRef, CMTime, Cf,
};
use crate::media::{MediaError, MediaResult};
use northroom_media::pixel_buffer::{CVPixelBufferRef, PixelBuffer};
use objc2::encode::{Encode, Encoding};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;

/// How many bits a second the encoder aims at: a window of 1280 by 800 points, mostly still
/// between moves, comes to about 2 MB in ten seconds.
const BITS_A_SECOND: i64 = 1_600_000;
/// A whole picture at least this often, in frames, so a player seeks and loops near any time.
const WHOLE_EVERY: i64 = 30;
/// Times are kept in milliseconds.
const TIMESCALE: i32 = 1000;
/// `AVAssetWriterStatusCompleted`.
const COMPLETED: isize = 2;
/// `kCVPixelBufferLock_ReadOnly` is not wanted: the buffer is written.
const LOCK_FOR_WRITING: u64 = 0;
/// `kCVAttachmentMode_ShouldPropagate`.
const PROPAGATE: u32 = 1;
/// The longest a picture waits for the encoder to take it.
const BUSY_MOST: std::time::Duration = std::time::Duration::from_secs(1);

#[allow(non_upper_case_globals)]
#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVFileTypeMPEG4: *const AnyObject;
    static AVMediaTypeVideo: *const AnyObject;
    static AVVideoCodecKey: CFTypeRef;
    static AVVideoCodecTypeH264: CFTypeRef;
    static AVVideoWidthKey: CFTypeRef;
    static AVVideoHeightKey: CFTypeRef;
    static AVVideoCompressionPropertiesKey: CFTypeRef;
    static AVVideoAverageBitRateKey: CFTypeRef;
    static AVVideoMaxKeyFrameIntervalKey: CFTypeRef;
    static AVVideoColorPropertiesKey: CFTypeRef;
    static AVVideoColorPrimariesKey: CFTypeRef;
    static AVVideoTransferFunctionKey: CFTypeRef;
    static AVVideoYCbCrMatrixKey: CFTypeRef;
    static AVVideoColorPrimaries_P3_D65: CFTypeRef;
    static AVVideoTransferFunction_ITU_R_709_2: CFTypeRef;
    static AVVideoYCbCrMatrix_ITU_R_709_2: CFTypeRef;
}

#[allow(non_upper_case_globals)]
#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    static kCVImageBufferColorPrimaries_P3_D65: CFTypeRef;
    static kCVImageBufferTransferFunction_ITU_R_709_2: CFTypeRef;
    static kCVImageBufferYCbCrMatrix_ITU_R_709_2: CFTypeRef;
    fn CVPixelBufferCreate(
        allocator: CFTypeRef,
        width: usize,
        height: usize,
        format: u32,
        attributes: CFTypeRef,
        out: *mut CVPixelBufferRef,
    ) -> i32;
    fn CVPixelBufferLockBaseAddress(buffer: CVPixelBufferRef, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buffer: CVPixelBufferRef, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buffer: CVPixelBufferRef) -> *mut c_void;
    fn CVPixelBufferGetBytesPerRow(buffer: CVPixelBufferRef) -> usize;
    fn CVBufferSetAttachment(buffer: CFTypeRef, key: CFTypeRef, value: CFTypeRef, mode: u32);
}

/// A `CVPixelBufferRef` as an Objective-C method takes it: a pointer to Core Video's buffer, not
/// an object, which `objc2` checks against the method's own types where debug assertions are on.
#[repr(transparent)]
struct PixelBufferRef(CVPixelBufferRef);

// SAFETY: a pointer to Core Video's opaque buffer, as `appendPixelBuffer:withPresentationTime:`
// declares it.
unsafe impl Encode for PixelBufferRef {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("__CVBuffer", &[]));
}

/// A film being written, a picture at a time, into a file of its own beside where it goes:
/// it is put in its place, whole, once it is finished.
pub struct Recording {
    writer: Retained<AnyObject>,
    input: Retained<AnyObject>,
    adaptor: Retained<AnyObject>,
    width: usize,
    height: usize,
    /// The file it is written into, and the one it becomes.
    writing: PathBuf,
    path: PathBuf,
    /// The time of the last picture taken, in milliseconds, if any was.
    last: Option<i64>,
}

// SAFETY: the writer, its input and its adaptor are used by one thread at a time, which may be
// another than the one that made them: AVFoundation's writer may be handed between threads.
unsafe impl Send for Recording {}

impl Recording {
    /// Begins a film of pictures `width` by `height` (each made even, as the encoder wants),
    /// to be the file at `path`.
    pub fn create(path: &Path, (width, height): (u32, u32)) -> MediaResult<Self> {
        let (width, height) = (even(width), even(height));
        if width == 0 || height == 0 {
            return Err(MediaError(
                "a film needs pictures at least 2 pixels a side".into(),
            ));
        }
        let mut writing = path.as_os_str().to_owned();
        writing.push(".writing");
        let writing = PathBuf::from(writing);
        // The writer refuses a file that is there; one left by a run that ended is not wanted.
        let _ = std::fs::remove_file(&writing);
        objc2::rc::autoreleasepool(|_| {
            let (writer, input, adaptor) = writer_of(&writing, (width, height))?;
            Ok(Self {
                writer,
                input,
                adaptor,
                width,
                height,
                writing,
                path: path.to_path_buf(),
                last: None,
            })
        })
    }

    /// Adds a picture shown from `seconds` into the film: `rgba` holds its rows top first, four
    /// bytes a pixel, at the film's width and height. The encoder is waited for while it is busy
    /// with the pictures before, for at most `BUSY_MOST`; a picture it still can't take then is
    /// left out, and so is one no later than the last. Call it off the thread that draws.
    pub fn picture(&mut self, rgba: &[u8], seconds: f64) -> MediaResult<()> {
        if rgba.len() != self.width * self.height * 4 {
            return Err(MediaError(
                "a picture of another size than the film's".into(),
            ));
        }
        let at = (seconds.max(0.0) * f64::from(TIMESCALE)).round() as i64;
        if self.last.is_some_and(|last| at <= last) {
            return Ok(());
        }
        objc2::rc::autoreleasepool(|_| {
            if !self.ready() {
                return Ok(());
            }
            let buffer = self.buffer_of(rgba)?;
            let time = CMTime::new(at, TIMESCALE);
            // SAFETY: the adaptor and the buffer are live; the time is valid.
            let added: Bool = unsafe {
                msg_send![&*self.adaptor, appendPixelBuffer: PixelBufferRef(buffer.as_ptr()), withPresentationTime: time]
            };
            if !added.as_bool() {
                // SAFETY: the writer is live; its error is an autoreleased `NSError` or nil.
                let error: *const AnyObject = unsafe { msg_send![&*self.writer, error] };
                // SAFETY: as above.
                let reason = unsafe { error_text(error) };
                return Err(MediaError(format!("add a picture to the film: {reason}")));
            }
            self.last = Some(at);
            Ok(())
        })
    }

    /// Ends the film `seconds` in, after its last picture, and puts it in its place. Errors,
    /// leaving nothing in its place, when it has no picture or the writer fails.
    pub fn finish(self, seconds: f64) -> MediaResult<PathBuf> {
        let Some(last) = self.last else {
            let _ = std::fs::remove_file(&self.writing);
            return Err(MediaError("the film has no picture".into()));
        };
        let end = ((seconds * f64::from(TIMESCALE)).round() as i64).max(last + 1);
        let finished = objc2::rc::autoreleasepool(|_| {
            // SAFETY: the input and the writer are live, and the writer is writing.
            unsafe {
                let _: () = msg_send![&*self.input, markAsFinished];
                let _: () =
                    msg_send![&*self.writer, endSessionAtSourceTime: CMTime::new(end, TIMESCALE)];
                // The writer's call that waits until the film is written. A check's recording
                // is written on a thread of its own (`Recording` is `Send`), which may wait.
                let _: Bool = msg_send![&*self.writer, finishWriting];
                let status: isize = msg_send![&*self.writer, status];
                let error: *const AnyObject = msg_send![&*self.writer, error];
                (status == COMPLETED)
                    .then_some(())
                    .ok_or_else(|| error_text(error))
            }
        });
        if let Err(reason) = finished {
            let _ = std::fs::remove_file(&self.writing);
            return Err(MediaError(format!("finish the film: {reason}")));
        }
        std::fs::rename(&self.writing, &self.path)
            .map_err(|error| MediaError(format!("put the film in its place: {error}")))?;
        Ok(self.path)
    }

    /// Whether the encoder takes another picture, waiting while it is busy for at most
    /// `BUSY_MOST`.
    fn ready(&self) -> bool {
        let given_up = std::time::Instant::now() + BUSY_MOST;
        loop {
            // SAFETY: the input is live and attached to a writer that is writing.
            let ready: Bool = unsafe { msg_send![&*self.input, isReadyForMoreMediaData] };
            if ready.as_bool() {
                return true;
            }
            if std::time::Instant::now() >= given_up {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// A pixel buffer holding `rgba`, in the order and colour the encoder takes.
    fn buffer_of(&self, rgba: &[u8]) -> MediaResult<PixelBuffer> {
        let surface = Cf::dictionary(&[])?;
        // SAFETY: the key is a framework constant and the value a live dictionary.
        let attributes =
            Cf::dictionary(&[(unsafe { kCVPixelBufferIOSurfacePropertiesKey }, surface.0)])?;
        let mut made: CVPixelBufferRef = ptr::null_mut();
        // SAFETY: the attributes are live; the buffer comes back +1 or not at all.
        let status = unsafe {
            CVPixelBufferCreate(
                ptr::null(),
                self.width,
                self.height,
                four_character_code(b"BGRA"),
                attributes.0,
                &mut made,
            )
        };
        // SAFETY: `made` is null or a buffer this code owns one reference to.
        let buffer = unsafe { PixelBuffer::from_owned(made) }
            .filter(|_| status == 0)
            .ok_or_else(|| MediaError(format!("no buffer for a picture: status {status}")))?;
        // SAFETY: the buffer is live; it is locked while its bytes are written, and each row
        // written is inside it (`bytes_per_row` is at least four bytes a pixel).
        unsafe {
            let raw = buffer.as_ptr();
            if CVPixelBufferLockBaseAddress(raw, LOCK_FOR_WRITING) != 0 {
                return Err(MediaError(
                    "the picture's buffer could not be written".into(),
                ));
            }
            let base = CVPixelBufferGetBaseAddress(raw).cast::<u8>();
            let stride = CVPixelBufferGetBytesPerRow(raw);
            for (row, pixels) in rgba.chunks_exact(self.width * 4).enumerate() {
                let into = std::slice::from_raw_parts_mut(base.add(row * stride), self.width * 4);
                bgra_from_rgba(pixels, into);
            }
            CVPixelBufferUnlockBaseAddress(raw, LOCK_FOR_WRITING);
            for (key, value) in [
                (
                    kCVImageBufferColorPrimariesKey,
                    kCVImageBufferColorPrimaries_P3_D65,
                ),
                (
                    kCVImageBufferTransferFunctionKey,
                    kCVImageBufferTransferFunction_ITU_R_709_2,
                ),
                (
                    kCVImageBufferYCbCrMatrixKey,
                    kCVImageBufferYCbCrMatrix_ITU_R_709_2,
                ),
            ] {
                CVBufferSetAttachment(raw as CFTypeRef, key, value, PROPAGATE);
            }
        }
        Ok(buffer)
    }
}

/// `side` rounded down to an even number of pixels.
fn even(side: u32) -> usize {
    (side & !1) as usize
}

/// Copies `rgba`'s pixels into `bgra`, red and blue swapped.
fn bgra_from_rgba(rgba: &[u8], bgra: &mut [u8]) {
    for (from, to) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0)
    {
        to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
    }
}

/// The writer of an MPEG-4 film of H.264 pictures `width` by `height` into `file`, its input,
/// and the adaptor that hands it pixel buffers; started, its session at time zero.
fn writer_of(
    file: &Path,
    (width, height): (usize, usize),
) -> MediaResult<(
    Retained<AnyObject>,
    Retained<AnyObject>,
    Retained<AnyObject>,
)> {
    let url = Cf::file_url(&file.to_string_lossy())?;
    let settings = video_settings((width, height))?;
    let (wide, tall) = (Cf::integer(width as i64)?, Cf::integer(height as i64)?);
    let bgra = Cf::integer(i64::from(four_character_code(b"BGRA")))?;
    // SAFETY: the keys are framework constants and the values live objects.
    let source = unsafe {
        Cf::dictionary(&[
            (kCVPixelBufferPixelFormatTypeKey, bgra.0),
            (kCVPixelBufferWidthKey, wide.0),
            (kCVPixelBufferHeightKey, tall.0),
        ])
    }?;
    // SAFETY: every object passed is live; each init returns an owned object or nil, and the
    // error out-pointer is valid, its object autoreleased.
    unsafe {
        let mut error: *mut AnyObject = ptr::null_mut();
        let allocated: Allocated<AnyObject> = msg_send![class!(AVAssetWriter), alloc];
        let writer: Option<Retained<AnyObject>> = msg_send![allocated, initWithURL: url.object(), fileType: AVFileTypeMPEG4, error: &mut error];
        let writer =
            writer.ok_or_else(|| MediaError(format!("write the film: {}", error_text(error))))?;
        let allocated: Allocated<AnyObject> = msg_send![class!(AVAssetWriterInput), alloc];
        let input: Option<Retained<AnyObject>> = msg_send![allocated, initWithMediaType: AVMediaTypeVideo, outputSettings: settings.object()];
        let input = input.ok_or_else(|| MediaError("make the film's input".into()))?;
        let allocated: Allocated<AnyObject> =
            msg_send![class!(AVAssetWriterInputPixelBufferAdaptor), alloc];
        let adaptor: Option<Retained<AnyObject>> = msg_send![allocated, initWithAssetWriterInput: &*input, sourcePixelBufferAttributes: source.object()];
        let adaptor = adaptor.ok_or_else(|| MediaError("make the film's adaptor".into()))?;
        let can_add: Bool = msg_send![&*writer, canAddInput: &*input];
        if !can_add.as_bool() {
            return Err(MediaError("the film cannot take H.264 pictures".into()));
        }
        let _: () = msg_send![&*writer, addInput: &*input];
        let started: Bool = msg_send![&*writer, startWriting];
        if !started.as_bool() {
            let error: *const AnyObject = msg_send![&*writer, error];
            return Err(MediaError(format!("start the film: {}", error_text(error))));
        }
        let _: () = msg_send![&*writer, startSessionAtSourceTime: CMTime::new(0, TIMESCALE)];
        Ok((writer, input, adaptor))
    }
}

/// What the encoder is asked for: H.264 at the film's size and bit rate, a whole picture at
/// least every `WHOLE_EVERY` frames, its colour tagged as the window's, Display P3.
fn video_settings((width, height): (usize, usize)) -> MediaResult<Cf> {
    let (wide, tall) = (Cf::integer(width as i64)?, Cf::integer(height as i64)?);
    let (rate, every) = (Cf::integer(BITS_A_SECOND)?, Cf::integer(WHOLE_EVERY)?);
    // SAFETY: the keys and values are framework constants and live objects.
    unsafe {
        let compression = Cf::dictionary(&[
            (AVVideoAverageBitRateKey, rate.0),
            (AVVideoMaxKeyFrameIntervalKey, every.0),
        ])?;
        let colour = Cf::dictionary(&[
            (AVVideoColorPrimariesKey, AVVideoColorPrimaries_P3_D65),
            (
                AVVideoTransferFunctionKey,
                AVVideoTransferFunction_ITU_R_709_2,
            ),
            (AVVideoYCbCrMatrixKey, AVVideoYCbCrMatrix_ITU_R_709_2),
        ])?;
        Cf::dictionary(&[
            (AVVideoCodecKey, AVVideoCodecTypeH264),
            (AVVideoWidthKey, wide.0),
            (AVVideoHeightKey, tall.0),
            (AVVideoCompressionPropertiesKey, compression.0),
            (AVVideoColorPropertiesKey, colour.0),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{probe, Pictures};

    /// A picture `width` by `height` whose left half is `left` and right half `right`.
    fn halves(width: u32, height: u32, left: [u8; 4], right: [u8; 4]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(if x < width / 2 { &left } else { &right });
            }
        }
        rgba
    }

    #[test]
    fn pictures_become_a_film_the_system_plays_back_frame_by_frame() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("clip.mp4");
        let mut film = Recording::create(&path, (64, 48)).expect("a film");
        let dark = halves(64, 48, [20, 20, 20, 255], [20, 20, 20, 255]);
        let split = halves(64, 48, [230, 230, 230, 255], [20, 20, 20, 255]);
        for frame in 0..15 {
            let picture = if frame < 8 { &dark } else { &split };
            film.picture(picture, f64::from(frame) / 15.0)
                .expect("a picture");
        }
        // A picture no later than the last is left out.
        film.picture(&dark, 0.5).expect("left out");
        assert!(film.picture(&dark[..16], 2.0).is_err(), "another size");
        let written = film.finish(1.0).expect("finished");
        assert_eq!(written, path);
        assert!(!folder.path().join("clip.mp4.writing").exists());
        let probed = probe(&path.to_string_lossy());
        assert_eq!(probed.dimensions, Some((64, 48)));
        let length = probed.duration_seconds.expect("a length");
        assert!((length - 1.0).abs() < 0.05, "{length}");
        // Played back as pictures, every frame comes, in order.
        let mut pictures = Pictures::open(&path.to_string_lossy(), 64).expect("pictures");
        let mut times = Vec::new();
        while let Some((_, seconds)) = pictures.next_picture(0.0).expect("a frame") {
            times.push(seconds);
        }
        assert_eq!(times.len(), 15, "{times:?}");
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
        // And from the start again.
        pictures.rewind().expect("rewound");
        let (_, first) = pictures
            .next_picture(0.0)
            .expect("a frame")
            .expect("the first");
        assert!(first < 0.05, "{first}");
    }

    #[test]
    fn a_film_with_no_picture_is_not_put_in_place() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("empty.mp4");
        let film = Recording::create(&path, (31, 21)).expect("a film");
        assert_eq!((film.width, film.height), (30, 20));
        assert!(film.finish(1.0).is_err());
        assert!(!path.exists());
        assert!(!folder.path().join("empty.mp4.writing").exists());
    }
}
