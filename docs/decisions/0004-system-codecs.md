# ADR-0004: Media goes through the system's codecs; nothing is bundled

- No FFmpeg. One decode path per system, no fallback.
- A JPEG XL picture (`.jxl`) is a picture where the system decodes it (2026-12-19): with Image I/O
  on every Mac the app runs on (macOS 14 and later), and with WIC on Windows once Microsoft's JPEG
  XL extension is installed, which `media::wic_decodes_extension` finds as it finds HEIC's. There it
  shows in its view, on its card and row, as a thumbnail, in a conversation's pictures, and on the
  phone, which is sent the file and decodes it with iOS's own (iOS 17 and later). On Linux it is a
  file with its details: the `image` crate the shell draws pictures with there has no JPEG XL
  decoder, and bundling one (libjxl, jxl-oxide) is the bundled codec this ADR rejects. A JPEG XL
  picture is not turned a quarter turn: its orientation is in its codestream's header, which would
  be written anew.
- A film is written the same way: a check's film of the app's own window (`ev:record`, a receipt's
  clip) is H.264 from AVFoundation's writer (`media::Recording`, 2026-12-19). Windows and Linux
  write none yet.
- **Why:** system decoders are hardware-accelerated, licensed and kept current. Direct use matched a
  library decode frame for frame and ran several times faster than FFmpeg's wrapper. Our own
  resampler makes sound identical on every system.
- **Rejected:**
  - Bundled FFmpeg: GPL and size. Linux FFmpeg has no stable interface.
  - FFmpeg wrapping platform decoders: several times slower.
  - The platform reader's decode and resample: on the Mac it fails on some H.264 and AV1 streams,
    and its audio lags.
  - A fallback decoder: it hides wrong frames.
